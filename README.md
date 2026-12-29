# cosmic-monitor
COSMIC System Monitor

This fork draws its interface with [GPUI](https://github.com/DM-CA-AI-Agent/gpui)
instead of libcosmic. It builds from inside a
[cosmic-epoch-gpui](https://github.com/DM-CA-AI-Agent/cosmic-epoch-gpui) checkout,
because the shared widgets live there in `cosmic-gpui/`:

```sh
cd cosmic-epoch-gpui/cosmic-monitor
cargo run --release
```

Building this repository on its own, including the Debian packaging, does not work yet.

Not ported yet: window buttons drawn by the app (it asks the desktop for a title bar),
the menu bar (Settings and About are in the sidebar), keyboard navigation other than
Escape, and cursor movement or paste in the search box.
