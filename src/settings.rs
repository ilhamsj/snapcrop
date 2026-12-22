use std::fs;
use std::path::PathBuf;

use gtk::prelude::*;
use gtk::{glib, Align, ButtonsType, FileChooserAction, MessageType, Orientation, ResponseType};

use crate::config::{ClipboardMode, Config, Mode};
use crate::Result;

const MODES: [(Mode, &str); 3] = [
    (Mode::WindowCropped, "Active window, browser bars cropped"),
    (Mode::Window, "Active window (full)"),
    (Mode::Area, "Select an area"),
];
const CLIPBOARD_MODES: [(ClipboardMode, &str); 2] = [
    (ClipboardMode::Path, "File path"),
    (ClipboardMode::Image, "Image"),
];

pub fn run() -> Result<()> {
    glib::set_prgname(Some("snapcrop"));
    gtk::init()?;

    // Unreadable settings must not lock the user out of the window that fixes them.
    let (config, problem) = match Config::load() {
        Ok(config) => (config, None),
        Err(e) => (
            Config::default(),
            Some(format!("{e}\n\nShowing the defaults instead.")),
        ),
    };

    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title("snapcrop Settings");
    window.set_icon_name(Some("snapcrop"));
    window.set_position(gtk::WindowPosition::Center);
    window.set_resizable(false);
    window.set_border_width(16);

    let mode = combo(&MODES, config.mode);
    let clipboard = combo(&CLIPBOARD_MODES, config.clipboard);

    let folder = gtk::Entry::new();
    folder.set_text(&config.save_dir.to_string_lossy());
    folder.set_width_chars(32);
    folder.set_hexpand(true);
    let browse = gtk::Button::with_mnemonic("_Browse…");
    let folder_row = gtk::Box::new(Orientation::Horizontal, 6);
    folder_row.pack_start(&folder, true, true, 0);
    folder_row.pack_start(&browse, false, false, 0);

    let crop = gtk::SpinButton::with_range(0.0, 2000.0, 1.0);
    crop.set_value(config.top_crop.into());
    crop.set_halign(Align::Start);
    crop.set_activates_default(true);
    crop.set_sensitive(config.mode == Mode::WindowCropped);

    let grid = gtk::Grid::new();
    grid.set_row_spacing(10);
    grid.set_column_spacing(12);
    let rows: [(&str, &gtk::Widget, &gtk::Widget); 4] = [
        ("_Capture mode", mode.upcast_ref(), mode.upcast_ref()),
        ("Save _folder", folder_row.upcast_ref(), folder.upcast_ref()),
        (
            "_Top crop height (px)",
            crop.upcast_ref(),
            crop.upcast_ref(),
        ),
        (
            "C_opy to clipboard",
            clipboard.upcast_ref(),
            clipboard.upcast_ref(),
        ),
    ];
    for (i, (text, widget, focus)) in rows.into_iter().enumerate() {
        let label = gtk::Label::with_mnemonic(text);
        label.set_mnemonic_widget(Some(focus));
        label.set_halign(Align::End);
        grid.attach(&label, 0, i as i32, 1, 1);
        grid.attach(widget, 1, i as i32, 1, 1);
    }

    let sound = gtk::CheckButton::with_mnemonic("Play a so_und");
    sound.set_active(config.sound);
    grid.attach(&sound, 1, rows.len() as i32, 1, 1);
    let notification = gtk::CheckButton::with_mnemonic("Show a _notification");
    notification.set_active(config.notification);
    grid.attach(&notification, 1, rows.len() as i32 + 1, 1, 1);

    let cancel = gtk::Button::with_mnemonic("Cance_l");
    let save = gtk::Button::with_mnemonic("_Save");
    save.style_context().add_class("suggested-action");
    let buttons = gtk::ButtonBox::new(Orientation::Horizontal);
    buttons.set_layout(gtk::ButtonBoxStyle::End);
    buttons.set_spacing(6);
    buttons.add(&cancel);
    buttons.add(&save);

    let content = gtk::Box::new(Orientation::Vertical, 16);
    content.add(&grid);
    content.add(&buttons);
    window.add(&content);

    save.set_can_default(true);
    window.set_default(Some(&save));
    folder.set_activates_default(true);

    mode.connect_changed(glib::clone!(
        #[weak]
        crop,
        move |mode| {
            crop.set_sensitive(selected(mode, &MODES) == Mode::WindowCropped);
        }
    ));
    browse.connect_clicked(glib::clone!(
        #[weak]
        window,
        #[weak]
        folder,
        move |_| {
            if let Some(path) = pick_folder(&window, &folder.text()) {
                folder.set_text(&path.to_string_lossy());
            }
        }
    ));
    cancel.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| window.close()
    ));
    save.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| {
            crop.update(); // commit a number that is still being typed
            let result = folder_path(&folder.text()).and_then(|save_dir| {
                Config {
                    mode: selected(&mode, &MODES),
                    save_dir,
                    top_crop: crop.value_as_int() as u16,
                    clipboard: selected(&clipboard, &CLIPBOARD_MODES),
                    sound: sound.is_active(),
                    notification: notification.is_active(),
                }
                .save()
            });
            match result {
                Ok(()) => window.close(),
                Err(e) => show_error(&window, &e.to_string()),
            }
        }
    ));
    window.connect_key_press_event(|window, event| {
        if event.keyval() == gtk::gdk::keys::constants::Escape {
            window.close();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.connect_destroy(|_| gtk::main_quit());

    window.show_all();
    if let Some(problem) = problem {
        show_error(&window, &problem);
    }
    gtk::main();
    Ok(())
}

fn combo<T: PartialEq>(options: &[(T, &str)], current: T) -> gtk::ComboBoxText {
    let combo = gtk::ComboBoxText::new();
    for (_, label) in options {
        combo.append_text(label);
    }
    let index = options.iter().position(|(value, _)| *value == current);
    combo.set_active(index.map(|i| i as u32));
    combo
}

fn selected<T: Copy>(combo: &gtk::ComboBoxText, options: &[(T, &str)]) -> T {
    options[combo.active().unwrap_or(0) as usize].0
}

/// Checks the typed folder and creates it if needed.
fn folder_path(text: &str) -> Result<PathBuf> {
    let text = text.trim();
    let path = match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            glib::home_dir().join(rest.trim_start_matches('/'))
        }
        _ => PathBuf::from(text),
    };
    if !path.is_absolute() {
        return Err("The save folder must be a full path, such as /home/you/Pictures".into());
    }
    fs::create_dir_all(&path).map_err(|e| format!("Cannot use {}: {e}", path.display()))?;
    Ok(path)
}

fn pick_folder(parent: &gtk::Window, current: &str) -> Option<PathBuf> {
    let dialog = gtk::FileChooserDialog::with_buttons(
        Some("Choose the save folder"),
        Some(parent),
        FileChooserAction::SelectFolder,
        &[
            ("_Cancel", ResponseType::Cancel),
            ("_Select", ResponseType::Accept),
        ],
    );
    dialog.set_create_folders(true);
    // Start in the current folder, or its nearest existing parent.
    if let Some(dir) = PathBuf::from(current).ancestors().find(|p| p.is_dir()) {
        dialog.set_current_folder(dir);
    }
    let path = (dialog.run() == ResponseType::Accept)
        .then(|| dialog.filename())
        .flatten();
    dialog.close();
    path
}

fn show_error(parent: &gtk::Window, text: &str) {
    let flags = gtk::DialogFlags::MODAL;
    let dialog = gtk::MessageDialog::new(
        Some(parent),
        flags,
        MessageType::Error,
        ButtonsType::Close,
        text,
    );
    dialog.run();
    dialog.close();
}
