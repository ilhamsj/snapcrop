"""One end-to-end scenario, run by run.sh inside an isolated session."""
import os
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image, ImageChops

BIN = os.environ["SNAPCROP_BIN"]
HOME = Path(os.environ["HOME"])
CONFIG = HOME / ".config/snapcrop/config.toml"
SHOTS = HOME / "out dir"
RED = (255, 0, 0)
SCREEN = (1280, 1024)
NOTIFICATION_DAEMON = "/usr/libexec/mate-notification-daemon/mate-notification-daemon"

processes = []
failures = 0


def check(name, passed, detail=""):
    global failures
    failures += not passed
    print("PASS" if passed else "FAIL", name, "" if passed else repr(detail), flush=True)


def wait(condition, timeout=10):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if result := condition():
            return result
        time.sleep(0.05)
    return None


def start(*command, **options):
    process = subprocess.Popen(command, stderr=subprocess.DEVNULL, **options)
    processes.append(process)
    return process


def run(*command):
    return subprocess.run(command, capture_output=True, timeout=20)


def xdo(*args):
    return run("xdotool", *map(str, args)).stdout.decode().strip()


def running(pattern):
    return run("pgrep", "-f", "--", f"{pattern}.*{HOME}").returncode == 0


def fake(name, body='echo "$@" >> "$HOME/$(basename "$0").log"'):
    """Replaces a program with a script that, by default, logs its arguments."""
    path = HOME / "bin" / name
    path.parent.mkdir(exist_ok=True)
    path.write_text(f"#!/bin/sh\n{body}\n")
    path.chmod(0o755)


def log(name):
    path = HOME / f"{name}.log"
    return path.read_text() if path.exists() else ""


def configure(mode="window-cropped", clipboard="path", crop=88):
    CONFIG.parent.mkdir(parents=True, exist_ok=True)
    CONFIG.write_text(
        f'mode = "{mode}"\nsave_dir = "{SHOTS}"\ntop_crop = {crop}\nclipboard = "{clipboard}"\n'
    )


def snap():
    result = run(BIN)
    return result.stdout.decode().strip()


def load(path):
    return Image.open(path).convert("RGB")


def shots():
    return list(SHOTS.glob("*.png"))


def clipboard(*args):
    return run("xclip", "-selection", "clipboard", "-o", *args).stdout


def screen():
    """The screen's contents, read without snapcrop."""
    path = HOME / "screen.png"
    run(sys.executable, "-c", f"""
import gi
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk
root = Gdk.get_default_root_window()
Gdk.pixbuf_get_from_window(root, 0, 0, *{SCREEN}).savev({str(path)!r}, "png", [], [])""")
    return load(path)


def start_display():
    read, write = os.pipe()
    size = "x".join(map(str, SCREEN))
    start("Xvfb", "-displayfd", str(write), "-screen", "0", f"{size}x24", "-nolisten", "tcp",
          pass_fds=[write])
    os.close(write)
    number = os.read(read, 16).decode().strip()
    os.environ.pop("XAUTHORITY", None)
    os.environ.update(DISPLAY=f":{number}", XDG_SESSION_TYPE="x11")


def start_wm():
    start("marco", "--no-composite")
    assert wait(lambda: b"#" in run("xprop", "-root", "_NET_SUPPORTING_WM_CHECK").stdout), "no WM"


def open_browser(*args):
    start(sys.executable, str(Path(__file__).with_name("browser.py")), *args)
    window = wait(lambda: xdo("search", "--name", "^fake browser$"))
    assert window and wait(lambda: xdo("getactivewindow") == window), "browser not active"
    time.sleep(0.8)  # let it paint


def open_settings():
    process = start(BIN, "--settings")
    assert wait(lambda: xdo("search", "--onlyvisible", "--name", "snapcrop Settings"))
    time.sleep(1)
    return process


def fill(mnemonic, text):
    xdo("key", f"alt+{mnemonic}")
    xdo("key", "ctrl+a")
    xdo("type", text)


def finish(process):
    try:
        return process.wait(10)
    except subprocess.TimeoutExpired:
        return None


def window():
    configure()
    result = run(BIN)
    check("no active window is an error", result.returncode == 1 and log("notify-send"), result)

    open_browser()
    path = snap()
    image = load(path)
    check("browser bars are cropped", image.size == (800, 512) and image.getpixel((5, 0)) != RED,
          image.size)
    check("path is on the clipboard", clipboard().decode() == path, path)

    configure("window")
    image = load(snap())
    column = [image.getpixel((400, y)) for y in range(image.height)]
    check("full window includes title bar", image.height > 600 and column.count(RED) == 88
          and column[0] != RED, image.size)

    check("quick shots never overwrite", len({snap(), snap(), snap()}) == 3)
    configure(crop=5000)
    check("too large a crop is ignored", load(snap()).size == (800, 600))
    CONFIG.write_text('mode = "bad"')
    check("invalid settings are an error", run(BIN).returncode == 1)


def fullscreen():
    configure()
    open_browser("fullscreen")
    image = load(snap())
    check("fullscreen is not cropped", image.size == SCREEN and image.getpixel((5, 5)) == RED,
          image.size)


def area():
    configure("area")
    open_browser()
    before = screen()

    def begin():
        process = start(BIN, stdout=subprocess.PIPE)
        time.sleep(1)
        return process

    process = begin()
    xdo("mousemove", 700, 600)
    xdo("mousedown", 1)
    xdo("mousemove", 500, 500)
    xdo("mousemove", 301, 202)
    xdo("mouseup", 1)
    image = load(process.communicate(timeout=10)[0].decode().strip())
    expected = before.crop((301, 202, 701, 601))
    check("selection matches the screen exactly", image.size == expected.size
          and ImageChops.difference(image, expected).getbbox() is None, image.size)

    for name, action in [("Escape", ("key", "Escape")), ("right click", ("click", 3))]:
        process = begin()
        xdo(*action)
        check(f"{name} cancels", finish(process) == 0 and len(shots()) == 1)

    process = begin()
    xdo("click", 1)
    time.sleep(0.3)
    check("a stray click is ignored", process.poll() is None)
    xdo("key", "Escape")
    finish(process)


def image():
    configure(clipboard="image")
    open_browser()
    data = Path(snap()).read_bytes()
    check("large image pastes intact", len(data) > 1_000_000
          and clipboard("-t", "image/png") == data, len(data))
    check("image type is offered", b"image/png" in clipboard("-t", "TARGETS"))
    check("clipboard helper is running", running("--serve-clipboard"))
    subprocess.run(["xclip", "-selection", "clipboard"], input=b"new",
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    check("helper exits once replaced", wait(lambda: not running("--serve-clipboard")))


def shortcut():
    configure()
    open_browser()
    xdo("key", "alt+p")
    check("Alt+P takes a screenshot", wait(lambda: len(shots()) == 1))
    configure("area")
    xdo("keydown", "alt")
    xdo("keydown", "p")
    time.sleep(0.3)
    xdo("keyup", "p")
    xdo("keyup", "alt")
    time.sleep(1)
    xdo("mousemove", 300, 300)
    xdo("mousedown", 1)
    xdo("mousemove", 400, 380)
    xdo("mouseup", 1)
    check("Alt+P starts a selection", wait(lambda: len(shots()) == 2))


def settings():
    process = open_settings()
    fill("t", "123")
    fill("f", "~/my shots")
    xdo("key", "alt+s")
    finish(process)
    text = CONFIG.read_text()
    check("settings are saved", "top_crop = 123" in text and f'"{HOME}/my shots"' in text
          and (HOME / "my shots").is_dir(), text)
    open_browser()
    size = load(snap()).size
    check("saved settings are used", size == (800, 477), size)


def picker():
    (HOME / "pick").mkdir()
    process = open_settings()
    fill("f", f"{HOME}/pick/missing")
    xdo("key", "alt+b")
    check("folder picker opens",
          wait(lambda: xdo("search", "--onlyvisible", "--name", "Choose the save folder")))
    time.sleep(1.5)
    xdo("key", "alt+s")
    time.sleep(1)
    xdo("key", "alt+s")
    finish(process)
    text = CONFIG.read_text()
    check("picked folder is saved", f'save_dir = "{HOME}/pick"' in text, text)


def feedback():
    configure()
    open_browser()
    path = snap()
    check("sound plays by default", wait(lambda: "camera-shutter" in log("paplay")))
    check("tile shows the full path",
          wait(lambda: f"Screenshot saved {path}\nPath copied" in log("notify-send")),
          log("notify-send"))
    process = open_settings()
    for key in ("alt+u", "alt+n", "alt+s"):
        xdo("key", key)
    finish(process)
    text = CONFIG.read_text()
    check("both can be turned off", "sound = false" in text and "notification = false" in text,
          text)
    for name in ("paplay", "notify-send"):
        (HOME / f"{name}.log").unlink()
    snap()
    time.sleep(1)
    check("nothing happens when off", not log("paplay") and not log("notify-send"))


def click():
    (HOME / "bin/notify-send").unlink()  # use the real one, with the real daemon
    fake("xdg-open")
    configure()
    open_browser()
    start(NOTIFICATION_DAEMON, "--replace")
    time.sleep(1)
    path = snap()
    tiles = wait(
        lambda: xdo("search", "--onlyvisible", "--class", "mate-notification-daemon").split())
    check("tile appears", tiles)
    time.sleep(1)
    lines = xdo("getwindowgeometry", "--shell", tiles[-1]).splitlines()
    box = {key: int(value) for key, value in (line.split("=") for line in lines)}
    xdo("mousemove", box["X"] + box["WIDTH"] // 2, box["Y"] + box["HEIGHT"] // 2)
    time.sleep(0.2)
    xdo("click", 1)
    check("click opens the image", wait(lambda: log("xdg-open").strip() == path), log("xdg-open"))
    check("tile helper exits after the click", wait(lambda: not running("--notify")))

    xdo("mousemove", 5, 1000)
    (HOME / "xdg-open.log").unlink(missing_ok=True)
    snap()
    check("tile helper waits", wait(lambda: running("--notify")))
    check("tile expires without opening",
          wait(lambda: not running("--notify"), 15) and not log("xdg-open"))


def old_notify():
    """libnotify before 0.8 rejects the options used for clicks."""
    fake("notify-send", 'case "$*" in *--action*|*--transient*) exit 1;; esac\n'
                        'echo "$@" >> "$HOME/notify-send.log"')
    configure()
    open_browser()
    path = snap()
    check("tile still appears", wait(lambda: path in log("notify-send")))


SCENARIOS = {f.__name__: f for f in (window, fullscreen, area, image, shortcut, settings, picker,
                                     feedback, click, old_notify)}


def main():
    os.environ["PATH"] = f"{HOME}/bin:{os.environ['PATH']}"
    fake("paplay")
    fake("notify-send")
    (HOME / ".config/glib-2.0/settings/keyfile").write_text(f"""\
[org/mate/marco/global-keybindings]
run-command-1='<Alt>p'
run-command-window-screenshot='disabled'
[org/mate/marco/keybinding-commands]
command-1='{BIN}'
""")
    try:
        start_display()
        start_wm()
        SCENARIOS[sys.argv[1]]()
    finally:
        for process in reversed(processes):
            if process.poll() is None:
                process.terminate()
    return failures > 0


sys.exit(main())
