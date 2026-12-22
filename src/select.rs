//! Manual area selection over a frozen, dimmed copy of the screen.

use std::thread::sleep;
use std::time::Duration;

use x11rb::connection::{Connection, RequestConnection};
use x11rb::cursor::Handle as CursorHandle;
use x11rb::protocol::xproto::{
    ConnectionExt, CreateGCAux, CreateWindowAux, EventMask, Gcontext, GrabMode, GrabStatus,
    ImageFormat, Pixmap, Rectangle, Screen, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::resource_manager::new_from_default;
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME};

use crate::capture::{Image, Rect};
use crate::Result;

const ESCAPE: u32 = 0xff1b;
const LEFT_BUTTON: u8 = 1;
const RIGHT_BUTTON: u8 = 3;
/// Smaller drags are treated as stray clicks.
const MIN_SIZE: i32 = 3;

/// Lets the user drag a rectangle. Escape or a right click returns None.
pub fn select_area(conn: &RustConnection, screen: &Screen, image: &Image) -> Result<Option<Rect>> {
    let (width, height) = (image.width, image.height);
    let bounds = Rect {
        x: 0,
        y: 0,
        w: width.into(),
        h: height.into(),
    };

    let gc = conn.generate_id()?;
    conn.create_gc(
        gc,
        screen.root,
        &CreateGCAux::new()
            .foreground(0x4a9eff)
            .graphics_exposures(0),
    )?;
    let new_pixmap = || -> Result<Pixmap> {
        let pixmap = conn.generate_id()?;
        conn.create_pixmap(screen.root_depth, pixmap, screen.root, width, height)?;
        Ok(pixmap)
    };
    let bright = new_pixmap()?;
    upload(conn, bright, gc, screen.root_depth, image, &image.data)?;
    let dim = new_pixmap()?;
    let dimmed: Vec<u8> = image
        .data
        .iter()
        .map(|&b| (u16::from(b) * 11 / 20) as u8)
        .collect();
    upload(conn, dim, gc, screen.root_depth, image, &dimmed)?;
    // Frames are composed here first, to avoid flicker.
    let canvas = new_pixmap()?;
    conn.copy_area(dim, canvas, gc, 0, 0, 0, 0, width, height)?;

    let resources = new_from_default(conn)?;
    let screen_num = conn
        .setup()
        .roots
        .iter()
        .position(|s| s.root == screen.root)
        .unwrap_or(0);
    let cursor = CursorHandle::new(conn, screen_num, &resources)?
        .reply()?
        .load_cursor(conn, "crosshair")?;

    let events = EventMask::EXPOSURE
        | EventMask::BUTTON_PRESS
        | EventMask::BUTTON_RELEASE
        | EventMask::POINTER_MOTION
        | EventMask::KEY_PRESS;
    let window = conn.generate_id()?;
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        window,
        screen.root,
        0,
        0,
        width,
        height,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .override_redirect(1)
            .background_pixmap(dim)
            .cursor(cursor)
            .event_mask(events),
    )?;
    conn.map_window(window)?;
    conn.flush()?;

    // The window manager may still hold its own grab from the shortcut.
    let pointer_events =
        EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION;
    let pointer = retry(|| {
        let mode = GrabMode::ASYNC;
        let grab = conn.grab_pointer(
            false,
            window,
            pointer_events,
            mode,
            mode,
            window,
            cursor,
            CURRENT_TIME,
        )?;
        Ok(grab.reply()?.status == GrabStatus::SUCCESS)
    })?;
    if !pointer {
        return Err("Cannot start area selection: another program is holding the mouse".into());
    }
    // Without the keyboard, Escape is unavailable but a right click still cancels.
    retry(|| {
        let mode = GrabMode::ASYNC;
        let grab = conn.grab_keyboard(false, window, CURRENT_TIME, mode, mode)?;
        Ok(grab.reply()?.status == GrabStatus::SUCCESS)
    })?;

    let escape = keycode(conn, ESCAPE)?;
    let mut start: Option<(i32, i32)> = None;
    let mut current: Option<Rect> = None;

    let result = loop {
        let mut pending = Some(conn.wait_for_event()?);
        let mut pointer = None;
        let mut done = None;
        let mut exposed = false;
        // Handle everything queued, then redraw once.
        while let Some(event) = pending {
            match event {
                Event::ButtonPress(e) if e.detail == LEFT_BUTTON => {
                    start = Some((e.root_x.into(), e.root_y.into()));
                }
                Event::ButtonPress(e) if e.detail == RIGHT_BUTTON => done = Some(None),
                Event::KeyPress(e) if Some(e.detail) == escape => done = Some(None),
                Event::MotionNotify(e) => pointer = Some((e.root_x.into(), e.root_y.into())),
                Event::ButtonRelease(e) if e.detail == LEFT_BUTTON => {
                    if let Some(from) = start.take() {
                        let rect = span(from, (e.root_x.into(), e.root_y.into())).intersect(bounds);
                        match rect.filter(|r| r.w >= MIN_SIZE && r.h >= MIN_SIZE) {
                            Some(r) => done = Some(Some(r)),
                            None => pointer = None,
                        }
                    }
                }
                Event::Expose(_) => exposed = true,
                _ => {}
            }
            if done.is_some() {
                break;
            }
            pending = conn.poll_for_event()?;
        }
        if let Some(result) = done {
            break result;
        }

        let next = match (start, pointer) {
            (Some(from), Some(to)) => span(from, to).intersect(bounds),
            (Some(_), None) => current,
            (None, _) => None,
        };
        if next != current {
            for r in [current, next].into_iter().flatten() {
                copy(conn, dim, canvas, gc, r)?;
            }
            if let Some(r) = next {
                copy(conn, bright, canvas, gc, r)?;
                let outline = Rectangle {
                    x: r.x as i16,
                    y: r.y as i16,
                    width: (r.w - 1) as u16,
                    height: (r.h - 1) as u16,
                };
                conn.poly_rectangle(canvas, gc, &[outline])?;
            }
            for r in [current, next].into_iter().flatten() {
                copy(conn, canvas, window, gc, r)?;
            }
            current = next;
        } else if exposed {
            copy(conn, canvas, window, gc, bounds)?;
        }
        conn.flush()?;
    };

    // Closing the connection frees everything else, including the grabs.
    conn.destroy_window(window)?;
    conn.flush()?;
    Ok(result)
}

/// The rectangle between two corners, both included.
fn span(a: (i32, i32), b: (i32, i32)) -> Rect {
    Rect {
        x: a.0.min(b.0),
        y: a.1.min(b.1),
        w: (a.0 - b.0).abs() + 1,
        h: (a.1 - b.1).abs() + 1,
    }
}

fn copy(conn: &RustConnection, from: u32, to: u32, gc: Gcontext, r: Rect) -> Result<()> {
    let (x, y) = (r.x as i16, r.y as i16);
    conn.copy_area(from, to, gc, x, y, x, y, r.w as u16, r.h as u16)?;
    Ok(())
}

/// Sends pixels in strips that fit the server's maximum request size.
fn upload(
    conn: &RustConnection,
    pixmap: Pixmap,
    gc: Gcontext,
    depth: u8,
    image: &Image,
    data: &[u8],
) -> Result<()> {
    let stride = usize::from(image.width) * 4;
    let rows = ((conn.maximum_request_bytes() - 64) / stride).max(1);
    for (i, strip) in data.chunks(rows * stride).enumerate() {
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            pixmap,
            gc,
            image.width,
            (strip.len() / stride) as u16,
            0,
            (i * rows) as i16,
            0,
            depth,
            strip,
        )?;
    }
    Ok(())
}

/// Retries for up to about a second until `attempt` succeeds.
fn retry(mut attempt: impl FnMut() -> Result<bool>) -> Result<bool> {
    for _ in 0..50 {
        if attempt()? {
            return Ok(true);
        }
        sleep(Duration::from_millis(20));
    }
    Ok(false)
}

fn keycode(conn: &RustConnection, keysym: u32) -> Result<Option<u8>> {
    let setup = conn.setup();
    let first = setup.min_keycode;
    let mapping = conn
        .get_keyboard_mapping(first, setup.max_keycode - first + 1)?
        .reply()?;
    let per_key = usize::from(mapping.keysyms_per_keycode).max(1);
    Ok(mapping
        .keysyms
        .chunks(per_key)
        .position(|syms| syms.contains(&keysym))
        .map(|i| first + i as u8))
}
