# newt-wm

newt-wm is a GPL fork of the [niri](https://github.com/YaLTeR/niri) Wayland compositor,
based on niri v26.04. It focuses on low-vision accessibility, starting with a built-in
screen magnifier.

## Fork policy

- The fork is pinned to the upstream v26.04 release on the `newt` branch.
- Upstream fixes are pulled in only deliberately, not tracked continuously.

## Baseline

`cargo test --workspace --exclude niri-visual-tests` on stock v26.04 passes:

| Crate | Passed | Failed |
|---|---|---|
| niri (lib) | 195 | 0 |
| niri-config (lib) | 18 | 0 |
| niri-config (wiki-parses) | 1 | 0 |
| niri-ipc | 2 | 0 |
| doc tests | 1 | 0 |

`niri-visual-tests` is excluded because it needs GTK4/graphene development libraries
that are not installed in the build environment.

### Known upstream failures

None.

## Verification

Date: 2026-12-05 (zoom feature).

### Automated results

- `cargo build --release`: succeeds.
- `cargo test --workspace --exclude niri-visual-tests`: all pass, 0 failed.

| Crate | Passed | Failed |
|---|---|---|
| niri (lib) | 208 | 0 |
| niri-config (lib) | 26 | 0 |
| niri-config (wiki-parses) | 1 | 0 |
| niri-ipc | 2 | 0 |
| doc tests | 1 | 0 |

### Screen filter headless check

Date: 2026-12-06. Headless nested session, software rendering.

- 1x, no filter: pass (normal colors).
- `toggle-invert` at 1x: pass (inverted, light background, no offset).
- Inverted + `set-zoom 3`: pass (magnified and inverted).
- `screenshot-screen` while inverted: pass (saved image is not inverted).
- `toggle-invert` off while at 3x: pass (whole screen redrawn uninverted).

### Hand-check results

Hardware class: ____  Result: ____ (filled in after the hand checks below are run)

### Pending hand checks

These need a human at a screen. Build with `cargo build --release`, then run
`target/release/niri` nested inside an existing Wayland session. The real-hardware
checks need a TTY session instead.

Nested run:

- [ ] Mod+scroll steps zoom 1 -> 2 -> 3 smoothly and back to 1.
- [ ] The point under the cursor stays put.
- [ ] At the corners, nothing shows past the edge.
- [ ] A playing browser video keeps playing while zoomed (frame-callback check).
- [ ] `niri msg action set-zoom 4` and `zoom-reset` work.

Captures stay unzoomed (while at 3x):

- [ ] The screenshot UI itself appears magnified on screen, like everything else.
- [ ] A screenshot saved from the screenshot UI, or by `niri msg action screenshot-screen`, is unzoomed.
- [ ] A screencast started from a browser shows the unzoomed desktop.

Real hardware (TTY session, two monitors):

- [ ] Each monitor zooms on its own.
- [ ] Unplugging and replugging a zoomed monitor does not crash, and it comes back at 1x.
- [ ] With `animations { off; }`, zoom changes are instant.
- [ ] Fractional scale (e.g. 1.5) stays sharp at the focal point and has no seams.
- [ ] Fractional scale 1.25x/1.5x: point under cursor and magnified pointer stay steady. Content steps by about (zoom-1) px per physical pixel of cursor motion because the pointer is drawn on whole pixels; this is expected at every scale, not a defect.
- [ ] Rotated output: zoom centres on the cursor.

Visuals (nested window, then real hardware):

- [ ] `toggle-invert` inverts every monitor; a screenshot taken while inverted is not inverted.
- [ ] Invert + zoom 3x together look right, with no un-inverted strip at the edges.
- [ ] `screen-dim-on` / `screen-dim-off` work from a terminal (for the idle script).
- [ ] With dim-inactive on, only the focused window is bright; the bar is never dimmed.
- [ ] Super+Left/Right flashes the newly focused window; moving the mouse across windows does not.
- [ ] With `animations { off; }` there is no flash.
- [ ] `toggle-dim-inactive` and `toggle-focus-flash` turn each effect off and back on.
- [ ] A video on the other monitor keeps playing while dimmed (dimming is an overlay, not a pause).
- [ ] With invert on, dim-inactive and focus flash still look right (known: they are composited before invert, so dimming lightens and the cyan flash appears orange).
