# App icon

A lime waveform on a dark tile with a lime rim, the suite's style. Lime (hue about 95) is the slot
the other Local apps' icons leave free. Sizes of 20 px and under come from a second master
(`localsound-small.svg`) with three fat bars: at that size the six bars of the full glyph merge
into one blob.

## Files

| File | What it is |
|---|---|
| `localsound.svg` | the master, in the suite's frame (100 px viewBox, tile corner radius 22, 3 px rim) |
| `localsound-small.svg` | the master for sizes of 20 px and under: three fat bars, no rim |
| `localsound-1024.png` | the master at 1024 px, for stores, README and the issue tracker |
| `hicolor/<size>x<size>/apps/com.localsound.app.png` | the freedesktop icon theme tree (16 to 512 px) and the runtime window icon (256 px) |
| `hicolor/scalable/apps/com.localsound.app.svg` | the scalable theme entry (a copy of the master) |
| `localsound.ico` | the Windows icon: 16, 20, 24, 32, 40, 48, 64, 128 and 256 px, packed by `cargo xtask ico` |

Every one of them is generated from the two SVGs by `packaging/icons.sh`; the outputs are committed,
so building and packaging never need `resvg`.

## Changing it

1. Edit the masters (`localsound.svg`, and `localsound-small.svg` for the small sizes). Keep the
   suite's frame and the lime hue, which is this app's slot among the Local icons.
2. Run `packaging/icons.sh` (needs `resvg`), then `cargo xtask assets`, and commit the outputs with
   this README and `assets/ATTRIBUTION.md` in the same commit.
3. The updater's 128 px icon comes from here by `sync-icons.ps1` in `local-libs` (never by hand):
   `-Mode pull` there, then `sync.ps1 -Crate update -Mode push`.
4. QA it the way the suite does: a vision agent reads 1024, 48, 32 and 16 px (the 16 px one must
   still read), and compares it side by side with the other Local icons.
