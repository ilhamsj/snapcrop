Build a lightweight Rust GUI screenshot utility called `snapcrop` for Linux Mint (X11), designed to be triggered by the `Alt+P` global shortcut.

### Behavior
- **Instant capture (no popup):** Running `snapcrop` (via `Alt+P`) must immediately take a screenshot using the last saved settings—no menu or prompt—save the PNG, copy the configured output to the clipboard, and exit.
- **Settings GUI:** Provide a way to open a compact Settings window (e.g. `snapcrop --settings`) where the user configures everything once. Settings must persist between runs with no manual config file editing.

### Requirements
- **Capture modes (selectable as default in Settings):**
  1. Active window with automatic cropping of the top browser chrome (tab bar + URL bar).
  2. Active window (full).
  3. Manual area selection.
- **Auto-save:** Save PNGs automatically to a user-chosen directory (`snap_YYYYMMDD_HHmmss.png`).
- **Auto-clipboard:** Copy either the **absolute file path** (default) or the **image** to the clipboard.
- **In-app Settings fields:** Default capture mode, save folder (with folder picker), top crop height in px, and clipboard output mode.

### Deliverables
1. Scaffold, build (`cargo build --release`), and test the project.
2. Make sure any required system tools are present.
3. Give me the final binary path to bind to `Alt+P` in Linux Mint Custom Shortcuts, plus the command to open Settings.
