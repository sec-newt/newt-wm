# Caret-following zoom

Goal: while zoomed in, the view keeps the text caret on screen as you type.

## Where the caret comes from

- **text-input-v3** would be built in, but Smithay drops every text-input request unless an
  input-method program (fcitx, ibus) is running. Most users don't run one.
- **AT-SPI** caret events (`object:text-caret-moved`) work without an IME, in GTK, Qt, Firefox,
  Chromium and LibreOffice. This is what Orca and the GNOME magnifier use. Chosen.

AT-SPI is read in a separate helper, `newt-caret`, so the compositor stays free of the
accessibility bus and costs nothing for people who don't zoom.

## Pieces

1. `zoom::follow_rect`: the focal point that brings a rect into view with the least panning,
   keeping `FOLLOW_MARGIN` (64 screen px) from the edge. No change while it's already in view.
2. `Monitor::active_window_rectangle`: the focused window's geometry on its output.
3. Action `zoom-follow-rect` (IPC only): rect relative to the focused window's surface, optional
   window `id` so a late request for a window that lost focus is ignored. Moves the cursor onto
   the new focal point, like `zoom-to-window`, so the next mouse motion doesn't snap back.
4. `newt-caret`:
   - turns on session accessibility, registers for caret moves and focus changes;
   - skips events from apps other than the focused window (pid check) and from objects that
     aren't focused (several views of one buffer all report);
   - asks the caret's character extents in window coordinates, falls back to the character
     before it at the end of a line, and clamps into the widget's visible box (extents ignore
     scrolling inside the widget);
   - retries registration for 30 s at login.

## Checked

- Unit tests for the pan maths and the helper's rect handling; a compositor test for the action.
- Headless sway + newt-wm + gtk3-demo with a hand-started AT-SPI bus: typing at 4x zoom moved the
  view along with the caret; only the focused view of a shared buffer was followed.

## Not yet

- Terminals without AT-SPI (foot, Alacritty) don't report a caret.
- A `zoom { follow-caret false; }` switch; for now stopping `newt-caret` turns it off.
