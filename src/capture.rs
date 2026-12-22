use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, ImageFormat, ImageOrder, Window};
use x11rb::rust_connection::RustConnection;

use crate::config::{Config, Mode};
use crate::{select, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// The part of `self` inside `other`, or None if they do not overlap.
    pub fn intersect(self, other: Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let w = (self.x + self.w).min(other.x + other.w) - x;
        let h = (self.y + self.h).min(other.y + other.h) - y;
        (w > 0 && h > 0).then_some(Rect { x, y, w, h })
    }

    /// Moves each edge outwards (or inwards, for negative values).
    fn grow(self, e: Extents) -> Rect {
        Rect {
            x: self.x - e.left,
            y: self.y - e.top,
            w: self.w + e.left + e.right,
            h: self.h + e.top + e.bottom,
        }
    }

    /// Cuts `px` off the top. Windows too short to crop are left whole.
    fn crop_top(self, px: i32) -> Rect {
        if px >= self.h {
            return self;
        }
        Rect {
            y: self.y + px,
            h: self.h - px,
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Extents {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

/// Raw 32-bit BGRX pixels, as delivered by the X server.
pub struct Image {
    pub width: u16,
    pub height: u16,
    pub data: Vec<u8>,
}

impl Image {
    pub fn to_rgb(&self) -> Vec<u8> {
        self.data
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0]])
            .collect()
    }

    fn crop(&self, r: Rect) -> Image {
        let stride = usize::from(self.width) * 4;
        let (x, w) = (r.x as usize * 4, r.w as usize * 4);
        let data = self
            .data
            .chunks_exact(stride)
            .skip(r.y as usize)
            .take(r.h as usize)
            .flat_map(|row| &row[x..x + w])
            .copied()
            .collect();
        Image {
            width: r.w as u16,
            height: r.h as u16,
            data,
        }
    }
}

/// Takes the configured screenshot. Returns None if the user cancelled.
pub fn capture(config: &Config) -> Result<Option<Image>> {
    let (conn, screen_num) =
        x11rb::connect(None).map_err(|e| format!("Cannot connect to the X server: {e}"))?;
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    // The live root geometry: the setup data can predate a resolution change.
    let geometry = conn.get_geometry(root)?.reply()?;
    let bounds = Rect {
        x: 0,
        y: 0,
        w: geometry.width.into(),
        h: geometry.height.into(),
    };

    match config.mode {
        Mode::Area => {
            let image = grab(&conn, root, bounds)?;
            Ok(select::select_area(&conn, screen, &image)?.map(|r| image.crop(r)))
        }
        mode => {
            let crop = (mode == Mode::WindowCropped).then_some(config.top_crop);
            let rect = window_rect(&conn, root, crop)?
                .intersect(bounds)
                .ok_or("The active window is off screen")?;
            grab(&conn, root, rect).map(Some)
        }
    }
}

/// Screen area of the active window.
///
/// With `crop` set, that is the client area minus `crop` pixels at the top;
/// otherwise it is the whole window including its title bar and borders.
fn window_rect(conn: &RustConnection, root: Window, crop: Option<u16>) -> Result<Rect> {
    let window = property(
        conn,
        root,
        atom(conn, "_NET_ACTIVE_WINDOW")?,
        AtomEnum::WINDOW.into(),
    )?
    .first()
    .copied()
    .filter(|&w| w != 0)
    .ok_or("There is no active window to capture")?;

    let geometry = conn.get_geometry(window)?.reply()?;
    let origin = conn.translate_coordinates(window, root, 0, 0)?.reply()?;
    let client = Rect {
        x: origin.dst_x.into(),
        y: origin.dst_y.into(),
        w: geometry.width.into(),
        h: geometry.height.into(),
    };

    // Apps drawing their own title bar (Chrome, GTK) include their drop shadow
    // in the window and publish its size here.
    let shadow = extents(conn, window, "_GTK_FRAME_EXTENTS")?.unwrap_or_default();
    let visible = client.grow(Extents {
        left: -shadow.left,
        right: -shadow.right,
        top: -shadow.top,
        bottom: -shadow.bottom,
    });

    match crop {
        // A fullscreen browser hides its tab and URL bars: nothing to crop.
        Some(_) if is_fullscreen(conn, window)? => Ok(visible),
        Some(px) => Ok(visible.crop_top(px.into())),
        None => {
            let frame = extents(conn, window, "_NET_FRAME_EXTENTS")?.unwrap_or_default();
            Ok(visible.grow(frame))
        }
    }
}

fn is_fullscreen(conn: &RustConnection, window: Window) -> Result<bool> {
    let states = property(
        conn,
        window,
        atom(conn, "_NET_WM_STATE")?,
        AtomEnum::ATOM.into(),
    )?;
    Ok(states.contains(&atom(conn, "_NET_WM_STATE_FULLSCREEN")?))
}

fn extents(conn: &RustConnection, window: Window, name: &str) -> Result<Option<Extents>> {
    let values = property(conn, window, atom(conn, name)?, AtomEnum::CARDINAL.into())?;
    Ok(match values[..] {
        [left, right, top, bottom] => Some(Extents {
            left: left as i32,
            right: right as i32,
            top: top as i32,
            bottom: bottom as i32,
        }),
        _ => None,
    })
}

fn property(conn: &RustConnection, window: Window, name: Atom, kind: Atom) -> Result<Vec<u32>> {
    let reply = conn
        .get_property(false, window, name, kind, 0, 1024)?
        .reply()?;
    Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
}

pub fn atom(conn: &RustConnection, name: &str) -> Result<Atom> {
    Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
}

fn grab(conn: &RustConnection, root: Window, r: Rect) -> Result<Image> {
    let (width, height) = (r.w as u16, r.h as u16);
    let reply = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            root,
            r.x as i16,
            r.y as i16,
            width,
            height,
            !0,
        )?
        .reply()?;
    let expected = usize::from(width) * usize::from(height) * 4;
    if !matches!(reply.depth, 24 | 32)
        || reply.data.len() != expected
        || conn.setup().image_byte_order != ImageOrder::LSB_FIRST
    {
        return Err(format!("Unsupported screen format (depth {})", reply.depth).into());
    }
    Ok(Image {
        width,
        height,
        data: reply.data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect {
        x: 10,
        y: 20,
        w: 100,
        h: 50,
    };

    #[test]
    fn crops_top() {
        assert_eq!(
            R.crop_top(30),
            Rect {
                x: 10,
                y: 50,
                w: 100,
                h: 20
            }
        );
        assert_eq!(R.crop_top(50), R);
    }

    #[test]
    fn clips_to_screen() {
        let screen = Rect {
            x: 0,
            y: 0,
            w: 60,
            h: 60,
        };
        assert_eq!(
            R.intersect(screen),
            Some(Rect {
                x: 10,
                y: 20,
                w: 50,
                h: 40
            })
        );
        assert_eq!(Rect { x: 60, ..R }.intersect(screen), None);
    }

    #[test]
    fn crops_image_and_converts_to_rgb() {
        // 3x2 image where every pixel's blue channel is its index.
        let data = (0..6).flat_map(|i| [i, 100, 200, 0]).collect();
        let image = Image {
            width: 3,
            height: 2,
            data,
        };
        let cropped = image.crop(Rect {
            x: 1,
            y: 1,
            w: 2,
            h: 1,
        });
        assert_eq!((cropped.width, cropped.height), (2, 1));
        assert_eq!(cropped.to_rgb(), [200, 100, 4, 200, 100, 5]);
    }
}
