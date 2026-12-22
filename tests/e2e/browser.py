"""A stand-in browser: 88 px of red "tab and URL bars" above random noise."""
import random
import sys

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, GdkPixbuf, GLib, Gtk

WIDTH, HEIGHT = 1280, 1024
random.seed(1)
noise = GdkPixbuf.Pixbuf.new_from_bytes(
    GLib.Bytes.new(random.randbytes(WIDTH * HEIGHT * 3)),
    GdkPixbuf.Colorspace.RGB, False, 8, WIDTH, HEIGHT, WIDTH * 3,
)


def draw(_, cairo):
    Gdk.cairo_set_source_pixbuf(cairo, noise, 0, 0)
    cairo.paint()
    cairo.set_source_rgb(1, 0, 0)
    cairo.rectangle(0, 0, WIDTH, 88)
    cairo.fill()


window = Gtk.Window(title="fake browser")
window.set_default_size(800, 600)
area = Gtk.DrawingArea()
area.connect("draw", draw)
window.add(area)
if "fullscreen" in sys.argv:
    window.fullscreen()
window.show_all()
Gtk.main()
