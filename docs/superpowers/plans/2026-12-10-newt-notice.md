# Newt Notice in newt-wm

The first Newt Notice (Python, Hyprland, Nov 2026, `~/.t3/projects/zoomtext-for-linux` on
persephone) drew its badges in a separate layer-shell window that polled the pointer position
~120 times a second. It always ran about a frame behind the cursor, which the design listed as
the first reason to turn it off. Prediction (`follow_lead_ms`) only hid some of it.

## What changed

- **Drawing moved into the compositor.** The strip is a texture painted once per change and
  placed at the pointer in the same render pass as the cursor, inside the zoom. No trail, no
  polling, no work while nothing is waiting. Not in screenshots or casts; hidden while a
  fullscreen window has focus.
- **The queue moved too** (`src/notice.rs`, a port of `queue.py`): urgent first, then oldest;
  same key updates; focus dwell clears normal/low but never urgent; low expire; closed windows
  drop their badges; one timer armed only for the next deadline.
- **Actions**: `notice-add` (IPC), `notice-jump [n]`, `notice-dismiss`, `notice-dismiss-all`,
  `toggle-notices`, `toggle-notice-sound`. `niri msg notices` and a `NoticesChanged` event.
  `notice-add` works while locked so a sudo prompt waits for the unlock.
- **Sounds** are played by the compositor on new badges (`pw-play`), only urgent while
  fullscreen.
- **Icons**: PNG from the desktop file's `Icon=`, hicolor or pixmaps, with a letter fallback.
  SVG-only apps get the letter: newer gdk-pixbuf loads SVG through sandboxed helper processes,
  which don't belong in a compositor.
- **`newt-notice` helper** (Rust, `newt-notice/`): watches `Notify` calls as a D-Bus monitor and
  urgent windows over the event stream, applies the rules from the same
  `~/.config/newt-notice/config.toml` (old drawing keys are reported as moved), and sends
  `notice-add`. No new crates.

## Checked

- 18 compositor tests (queue, icons, PNG decoding, placement, jump, dwell, close, dismiss,
  lock) and 8 helper tests.
- Headless sway + newt-wm: badges drawn under the pointer at 1x and 3x; urgent edge, foot icon,
  letter, "+2"; jump and dismiss-all.
- With mako as the notification server in a private D-Bus session: a terminal turning urgent and
  a vesktop notification raised badges; a Steam notification didn't; mako kept working.

## Not yet

- Tab-level jumps (needs to be the notification server and invoke the default action).
- Speaking the badge (newt-speak could announce `NoticesChanged`).
- `history` of ignored notifications.
