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

### Black ICE (Plan 4)

Date: 2026-12-09. `cargo build --release` succeeds.
`cargo test --workspace --exclude niri-visual-tests`: all pass, 0 failed.

| Crate | Passed | Failed |
|---|---|---|
| niri (lib) | 330 | 0 |
| niri-config (lib) | 47 | 0 |
| niri-config (wiki-parses) | 3 | 0 |
| niri-ipc | 3 | 0 |
| doc tests | 1 | 0 |

Software-GL tests (in the test suite) render real frames and check: the CRT shader compiles,
scanlines repeat every `scanline-spacing` px, curved mode blacks the corners, CRT at 3x zoom
renders identically to 1x on a flat background, captures never include the CRT, a custom CRT
shader is used and a broken one falls back, `via` stops land in place, and a spotlight halves
the brightness behind it.

Headless nested session (sway headless + nested niri + grim, software rendering, the
`black-ice.kdl` example):

- 5-stop spectrum focus ring: pass.
- `set-crt-mode flat`: pass (scanlines, mask, edge colour split; text readable).
- `set-crt-mode curved`: pass (barrel bend, black bezel).
- CRT + `set-zoom 3`: pass (scanlines stay at screen spacing, not magnified).
- `screenshot-screen` with CRT on and zoomed: pass (saved image has neither).
- Scratchpad shown: pass (workspace behind dimmed and blurred, magenta ring); hidden: gone.
- Spin: covered by tests (redraws only while visible, still with animations off); smoothness
  needs real hardware.

Pending hand checks for Black ICE (real hardware):

- [ ] CRT readable enough to keep on for a while; the curved pointer offset at the corners is acceptable.
- [ ] Spin smoothness on both monitors (60 Hz, VRR), and GPU use at idle with spin on.
- [ ] The polkit prompt and GTK file picker get the spotlight.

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

### Pending hand checks: modes, minimize, scratchpads

Use `docs/newt/black-ice.kdl` merged into a test config (remove the stock `Mod+D` and
`Mod+Page_Down/Up` binds first). Nested run, then real hardware.

Modes:

- [ ] `Mod+D` turns the focus ring green; Left/Right move focus; `Shift` pressed alone does not leave the mode, and `Shift+Left` then moves the column.
- [ ] `1` moves the window to workspace 1 and leaves the mode; Escape and an unbound key also leave it (the unbound key is swallowed).
- [ ] `Mod+E` (magenta) then `T` starts a terminal, and the mode is off afterwards.
- [ ] `Mod+A` (amber): the mouse wheel zooms, `I` inverts, `D` dims, and the mode stays on until Escape.
- [ ] Locking the screen with a mode on, then unlocking, leaves the normal binds working.
- [ ] `niri msg event-stream` prints `Mode changed: window` and `Mode changed: none`.

Minimize:

- [ ] `Mod+Page_Down` hides the focused window and focus moves on; `Mod+Page_Up` brings it back focused.
- [ ] Alt+Tab lists the minimized window; confirming it restores it.
- [ ] A minimize button in a GTK client-side-decorated app minimizes it.
- [ ] waybar `wlr/taskbar`: the minimized window stays listed; clicking it restores it, clicking the active window minimizes it (if waybar is set to).
- [ ] `niri msg windows` shows `Minimized: yes` and workspace `(none)`.
- [ ] With `minimize { restore-to-original-workspace; }`, a window comes back on the workspace it left.
- [ ] A floating window restores at its old position, and on the current output if it was moved there.

Scratchpads:

- [ ] `Mod+Shift+S` hides the focused window; `Mod+S` shows it floating and focused; `Mod+S` again hides it.
- [ ] A second window moved into a shown "magic" scratchpad joins it; both hide and show together.
- [ ] With the scratchpad shown on workspace 1, switch to workspace 2 and press `Mod+S`: it comes over and focuses (it does not hide).
- [ ] The drop-down terminal (`scratch-term`) starts hidden at login without taking focus; `Mod+Ctrl+Return` shows and hides it.
- [ ] Toggling floating on a shown scratchpad window removes it from the scratchpad (`niri msg windows` no longer shows `Scratchpad:`).
- [ ] Closing a hidden scratchpad window (for example a tray app quitting) does not crash niri.
- [ ] Clicking a hidden scratchpad window in a taskbar shows its scratchpad and focuses it.

### Pending hand checks: speech

Build both programs with `cargo build --release -p niri -p newt-speak`, and put `newt-speak`
on `PATH` (for example a link in `~/.local/bin`). Use `docs/newt/black-ice.kdl`, which starts
`newt-speak`, binds it in the A11Y mode and uses the Piper backend. That needs `piper` (or
`piper-tts`), `pw-play` (or `aplay`), and a Piper voice (`.onnx` plus its `.onnx.json`) in
`~/.local/share/piper-voices` (`$XDG_DATA_HOME/piper-voices` when `XDG_DATA_HOME` is set and not empty) or
named with `piper-voice`. To use Speech Dispatcher instead,
delete the `backend "piper"` line, install `speech-dispatcher` and choose its voice with
`spd-conf`.

- [ ] `newt-speak say "hello"` speaks in the chosen voice.
- [ ] Switching workspace, a mode on and off, minimize and restore, and showing and hiding a
      scratchpad each speak once.
- [ ] `A` in A11Y mode says "Focus announcements on"; quick Left/Right presses then speak only
      the window focus lands on.
- [ ] `W` speaks the focused window; `X` cuts a long sentence off.
- [ ] `volume` in the `speech` section changes the speech volume when saved: with Piper,
      saving stops a sentence that is playing and the next sentence uses the new volume.
      With PipeWire or PulseAudio, speech also has its own slider in `pavucontrol` (not with
      ALSA-only `aplay`).
- [ ] Full session with Orca running: workspace switches are spoken once, not twice, and Orca
      reads mode, minimize and scratchpad changes.
- [ ] With the Speech Dispatcher backend, killing `speech-dispatcher` mid-session: the next announcement still works.
- [ ] Quitting newt-wm also ends `newt-speak`.
