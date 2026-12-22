//! X11 clipboard contents live in the process that copied them, so a small
//! background copy of snapcrop stays alive until something else is copied.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt, CreateWindowAux, EventMask, PropMode,
    Property, SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass,
    SELECTION_NOTIFY_EVENT,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_FROM_PARENT, NONE};

use crate::capture::atom;
use crate::config::ClipboardMode;
use crate::Result;

pub const SERVE_FLAG: &str = "--serve-clipboard";
const READY: &[u8] = b"ok";
/// Larger contents are sent in pieces of this size (the INCR protocol).
const CHUNK: usize = 256 * 1024;

/// Copies the screenshot, returning once it can be pasted.
pub fn copy(mode: ClipboardMode, path: &Path) -> Result<()> {
    let mode = match mode {
        ClipboardMode::Path => "path",
        ClipboardMode::Image => "image",
    };
    let mut child = Command::new(std::env::current_exe()?)
        .args([SERVE_FLAG, mode])
        .arg(path)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    let mut reply = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut reply)?;
    if reply != READY {
        return Err("could not take over the clipboard".into());
    }
    Ok(())
}

/// Runs the background process: owns the clipboard until it is replaced.
pub fn serve(mode: &str, path: &Path) -> Result<()> {
    let (conn, screen_num) = x11rb::connect(None)?;
    let (data, targets) = match mode {
        "image" => (fs::read(path)?, vec![atom(&conn, "image/png")?]),
        _ => (
            path.to_str()
                .ok_or("path is not valid UTF-8")?
                .as_bytes()
                .to_vec(),
            vec![
                atom(&conn, "UTF8_STRING")?,
                atom(&conn, "text/plain;charset=utf-8")?,
                atom(&conn, "text/plain")?,
                AtomEnum::STRING.into(),
            ],
        ),
    };

    let window = conn.generate_id()?;
    let root = conn.setup().roots[screen_num].root;
    conn.create_window(
        0,
        window,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        COPY_FROM_PARENT,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )?;

    let clipboard = atom(&conn, "CLIPBOARD")?;
    let time = server_time(&conn, window)?;
    conn.set_selection_owner(window, clipboard, time)?;
    if conn.get_selection_owner(clipboard)?.reply()?.owner != window {
        return Err("clipboard is busy".into());
    }
    signal_ready()?;

    let mut server = Server {
        targets_atom: atom(&conn, "TARGETS")?,
        timestamp_atom: atom(&conn, "TIMESTAMP")?,
        incr_atom: atom(&conn, "INCR")?,
        conn,
        data,
        targets,
        time,
        transfers: Vec::new(),
    };
    let mut owner = true;
    while owner || !server.transfers.is_empty() {
        match server.conn.wait_for_event()? {
            Event::SelectionClear(_) => owner = false,
            Event::SelectionRequest(e) => server.answer(&e)?,
            Event::PropertyNotify(e) if e.state == Property::DELETE => {
                server.continue_transfer(e.window, e.atom)?;
            }
            // The requesting window went away mid-transfer.
            Event::DestroyNotify(e) => server.transfers.retain(|t| t.window != e.window),
            _ => {}
        }
    }
    Ok(())
}

/// Tells the parent we are ready, then closes stdout so it stops waiting.
fn signal_ready() -> Result<()> {
    use std::os::fd::{FromRawFd, OwnedFd};
    let mut out = std::io::stdout();
    out.write_all(READY)?;
    out.flush()?;
    // SAFETY: fd 1 is this process's stdout pipe and nothing writes to it again.
    drop(unsafe { OwnedFd::from_raw_fd(1) });
    Ok(())
}

/// Current X server time, needed to claim a selection reliably.
fn server_time(conn: &RustConnection, window: Window) -> Result<u32> {
    let prop = AtomEnum::WM_NAME;
    conn.change_property8(PropMode::APPEND, window, prop, AtomEnum::STRING, &[])?;
    conn.flush()?;
    loop {
        if let Event::PropertyNotify(e) = conn.wait_for_event()? {
            return Ok(e.time);
        }
    }
}

struct Transfer {
    window: Window,
    property: Atom,
    target: Atom,
    offset: usize,
}

struct Server {
    conn: RustConnection,
    data: Vec<u8>,
    targets: Vec<Atom>,
    time: u32,
    transfers: Vec<Transfer>,
    targets_atom: Atom,
    timestamp_atom: Atom,
    incr_atom: Atom,
}

impl Server {
    fn answer(&mut self, e: &SelectionRequestEvent) -> Result<()> {
        // Very old clients leave the property unset and expect the target name.
        let property = if e.property == NONE {
            e.target
        } else {
            e.property
        };
        let conn = &self.conn;
        let (window, replace) = (e.requestor, PropMode::REPLACE);

        let mut accepted = true;
        if e.target == self.targets_atom {
            let mut list = vec![self.targets_atom, self.timestamp_atom];
            list.extend(&self.targets);
            conn.change_property32(replace, window, property, AtomEnum::ATOM, &list)?;
        } else if e.target == self.timestamp_atom {
            conn.change_property32(replace, window, property, AtomEnum::INTEGER, &[self.time])?;
        } else if !self.targets.contains(&e.target) {
            accepted = false;
        } else if self.data.len() <= CHUNK {
            conn.change_property8(replace, window, property, e.target, &self.data)?;
        } else {
            let events = EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY;
            conn.change_window_attributes(
                window,
                &ChangeWindowAttributesAux::new().event_mask(events),
            )?;
            let size = self.data.len() as u32;
            conn.change_property32(replace, window, property, self.incr_atom, &[size])?;
            self.transfers
                .retain(|t| (t.window, t.property) != (window, property));
            self.transfers.push(Transfer {
                window,
                property,
                target: e.target,
                offset: 0,
            });
        }

        let notify = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: e.time,
            requestor: window,
            selection: e.selection,
            target: e.target,
            property: if accepted { property } else { NONE },
        };
        self.conn
            .send_event(false, window, EventMask::NO_EVENT, notify)?;
        self.conn.flush()?;
        Ok(())
    }

    /// The receiver deleted the property, meaning it is ready for more data.
    /// A final empty chunk marks the end.
    fn continue_transfer(&mut self, window: Window, property: Atom) -> Result<()> {
        let Some(i) = self
            .transfers
            .iter()
            .position(|t| (t.window, t.property) == (window, property))
        else {
            return Ok(());
        };
        let transfer = &mut self.transfers[i];
        let end = (transfer.offset + CHUNK).min(self.data.len());
        let chunk = &self.data[transfer.offset..end];
        self.conn
            .change_property8(PropMode::REPLACE, window, property, transfer.target, chunk)?;
        self.conn.flush()?;
        transfer.offset = end;
        if chunk.is_empty() {
            self.transfers.swap_remove(i);
        }
        Ok(())
    }
}
