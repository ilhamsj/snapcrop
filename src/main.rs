mod capture;
mod clipboard;
mod config;
mod feedback;
mod select;
mod settings;

use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use capture::Image;
use config::Config;

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

const USAGE: &str = "\
snapcrop - instant X11 screenshots

Usage:
  snapcrop             Take a screenshot using the saved settings
  snapcrop --settings  Open the settings window
  snapcrop --help      Show this help
  snapcrop --version   Show the version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let result = match args.as_slice() {
        [] => snap(),
        ["--settings"] => settings::run(),
        // Internal: the background process that keeps the clipboard available.
        [clipboard::SERVE_FLAG, mode, path] => clipboard::serve(mode, Path::new(path)),
        // Internal: the background process that waits for a click on the tile.
        [feedback::NOTIFY_FLAG, copied, path] => feedback::notify(copied, Path::new(path)),
        ["--help" | "-h"] => {
            println!("{USAGE}");
            Ok(())
        }
        ["--version" | "-V"] => {
            println!("snapcrop {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("snapcrop: {e}");
            // Launched from a shortcut there is no terminal, so also notify.
            if args.is_empty() {
                let _ = Command::new("notify-send")
                    .args(["-i", "dialog-error", "snapcrop", &e.to_string()])
                    .status();
            }
            ExitCode::FAILURE
        }
    }
}

fn snap() -> Result<()> {
    let config = Config::load()?;
    let Some(image) = capture::capture(&config)? else {
        return Ok(()); // selection cancelled
    };
    let path = save(&image, &config.save_dir)?;
    println!("{}", path.display());
    clipboard::copy(config.clipboard, &path)
        .map_err(|e| format!("Saved {}, but copying failed: {e}", path.display()))?;
    feedback::show(&config, &path);
    Ok(())
}

fn save(image: &Image, dir: &Path) -> Result<PathBuf> {
    fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    let stamp = gtk::glib::DateTime::now_local()?.format("%Y%m%d_%H%M%S")?;

    // Never overwrite: a second shot within the same second gets a suffix.
    let mut n = 1;
    let (file, path) = loop {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!("_{n}")
        };
        let path = dir.join(format!("snap_{stamp}{suffix}.png"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => break (file, path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(format!("Cannot write {}: {e}", path.display()).into()),
        }
    };

    if let Err(e) = write_png(image, file) {
        let _ = fs::remove_file(&path);
        return Err(format!("Cannot write {}: {e}", path.display()).into());
    }
    Ok(path)
}

fn write_png(image: &Image, file: fs::File) -> Result<()> {
    let mut out = BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut out, image.width.into(), image.height.into());
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&image.to_rgb())?;
    writer.finish()?;
    out.flush()?;
    Ok(())
}
