//! Tells the user a screenshot was taken, without delaying exit.

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use gtk::glib;

use crate::config::{ClipboardMode, Config};
use crate::Result;

pub const NOTIFY_FLAG: &str = "--notify";
const SOUND: &str = "/usr/share/sounds/freedesktop/stereo/camera-shutter.oga";

pub fn show(config: &Config, path: &Path) {
    if config.sound {
        launch(Command::new("paplay").arg(SOUND));
    }
    if config.notification {
        // Waiting for a click outlives this process, so hand it to a new one.
        match std::env::current_exe() {
            Ok(exe) => {
                let copied = match config.clipboard {
                    ClipboardMode::Path => "Path copied to clipboard",
                    ClipboardMode::Image => "Image copied to clipboard",
                };
                launch(Command::new(exe).args([NOTIFY_FLAG, copied]).arg(path));
            }
            Err(e) => eprintln!("snapcrop: cannot show a notification: {e}"),
        }
    }
}

/// Runs the background process: shows the tile and opens the image if clicked.
pub fn notify(copied: &str, path: &Path) -> Result<()> {
    let location = path.to_string_lossy();
    let body = format!("{}\n{copied}", glib::markup_escape_text(&location));
    let command = |extra: &[&str]| {
        Command::new("notify-send")
            .args(["--app-name=snapcrop", "--expire-time=5000", "--icon"])
            .arg(path) // the screenshot itself, as a thumbnail
            .args(extra)
            .args(["Screenshot saved", &body])
            .output()
    };
    // The "default" action is a click on the tile; notify-send then waits and
    // prints its name.
    let output = command(&["--transient", "--action=default=Open"])?;
    if !output.status.success() {
        // Before libnotify 0.8 (Mint 21) these options do not exist.
        command(&[])?;
    }
    if output.stdout.trim_ascii() == b"default" {
        launch(Command::new("xdg-open").arg(path));
    }
    Ok(())
}

/// Starts a program without waiting. The screenshot is already saved, so a
/// missing player or notifier is not worth failing over.
fn launch(command: &mut Command) {
    let result = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    if let Err(e) = result {
        eprintln!(
            "snapcrop: cannot run {}: {e}",
            command.get_program().to_string_lossy()
        );
    }
}
