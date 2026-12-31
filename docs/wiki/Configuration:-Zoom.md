The `zoom` config section configures the built-in screen magnifier.

Zoom is per-output: a zoom action acts on the output under the cursor (falling back to the active output), and other outputs keep their own level.
The zoomed view is centred on the cursor: the point under the cursor stays put while everything around it scales away from it.
Zoom only affects what is shown on the monitor.
Screencasts and screenshots always render unzoomed.

Level `1.0` means no zoom and costs no rendering work (the offscreen texture stays allocated after the first zoom until the output goes away).

Here are the available options along with their default values.

```kdl
zoom {
    // How much each zoom-in or zoom-out changes the level (additive).
    // Must be greater than 0 and at most 10.
    step 1.0

    // The maximum zoom level. Between 1 and 100.
    // The minimum level is fixed at 1.0.
    max 10.0

    // After a mouse click, how long (in ms) the view ignores caret and focus
    // reports, so clicking into a field never moves the pointer. 0 turns it off.
    click-pause-ms 500

    // Whether the view pans to the text caret and the focused control (on by default).
    // follow false
}
```

### Actions

- `zoom-in`: increase the zoom level by `step`, up to `max`.
- `zoom-out`: decrease the zoom level by `step`, down to 1.0.
- `zoom-reset`: return to level 1.0.
- `set-zoom <level>`: set an exact zoom level, clamped to 1.0 through `max`. Integers work too, e.g. `set-zoom 4`.
  In config binds the level must be between 1 and 100, or the config fails to parse; an accepted level is then clamped to `max`.
  From the command line (`niri msg action set-zoom <level>`) any number is accepted and clamped to 1.0 through `max`.
- `zoom-to-window`: zoom the output with the focused window so that window fills the screen width, up to `max`.
  A window that fits is centred on screen; a taller one shows its top edge first.
  The cursor moves to the zoom's centre point, so the view stays put until you move it.
  A window as wide as the screen resets the zoom to 1.0.

### Find the pointer

The `locate-pointer` action draws a ring around the cursor that shrinks onto it, twice, over about a second and a half.
It also shows a pointer that was hidden while typing.
The ring is drawn on the monitor only, never in screenshots or screencasts, and is magnified along with everything else while zoomed.

```kdl
locate-pointer {
    // Ring color.
    color "#ffd900"

    // Radius the ring starts at, in logical pixels. Between 50 and 2000.
    size 250
}

binds {
    Mod+Slash { locate-pointer; }
}
```

### Follow the text caret

`newt-caret` is a small helper that keeps the text caret in view while you type, so you don't have to steer the zoom with the mouse.
Apps report caret moves on the accessibility bus (AT-SPI), the same way they do for the Orca screen reader.
For each move in the focused window, `newt-caret` sends newt-wm the caret's position, and newt-wm pans just far enough to keep it 64 screen pixels from the edge.
When zoom is off, newt-wm ignores it.

Build it and start it with your session:

```sh
cargo build --release -p newt-caret
cp target/release/newt-caret ~/.local/bin/
```

```kdl
spawn-at-startup "newt-caret"
```

The view pans by moving the pointer, since the zoom follows the pointer.
With `cursor { hide-when-typing; }` the pointer stays hidden while you type.
Moving the mouse carries on from there, without a jump.

The mouse always wins: once you move or click it, nothing pans until you press a key again.
Apps report carets and focus on their own time (a page finishing loading, a chat scrolling), and that must not take the pointer from your hand.
Holding a modifier, as for zooming with <kbd>Mod</kbd> and the wheel, doesn't count as a key press.
Neither does typing with an on-screen keyboard or a tool like `wtype`, so after using the mouse the view follows those only once a key on a real keyboard is pressed.

To turn following off, set `follow false`, or bind `toggle-zoom-follow` to switch it at runtime.
This is separate from `toggle-focus-highlight`, which only hides the outline (and the panning that comes with it), not caret following:

```kdl
binds {
    Mod+Alt+V { toggle-zoom-follow; }
}
```

A mouse click pauses following for `click-pause-ms` (half a second by default).
Clicking into a field makes the app report focus and a caret, but what you clicked is already under the pointer, so panning to it would only move the pointer away.
Apps sometimes report the wrong place, too, and that would send the pointer somewhere else on the page.
The focus outline is still drawn; only the pan is skipped.
Typing after the pause is followed as usual.

It works with apps that support accessibility: GTK, Qt, Firefox, Chromium, LibreOffice and others.
Terminals without accessibility support, such as foot and Alacritty, don't report their caret.
`newt-caret` needs `at-spi2-core`, which most desktops already have.
Set `NEWT_CARET_DEBUG=1` to print each caret position it sends.

`newt-caret` also outlines the focused button, field or list row and pans the zoom to it as focus moves; see [Focus Highlight](./Configuration:-Focus-Highlight.md).

Other tools can pan the zoom the same way with the `zoom-follow-rect` action. The rectangle is relative to the focused window's surface:

```sh
niri msg action zoom-follow-rect --x 120 --y 300 --width 2 --height 20
```

If the app counts in other units, say so and newt-wm converts; see [Focus Highlight](./Configuration:-Focus-Highlight.md#actions).

### Default binds

```kdl
binds {
    Mod+WheelScrollUp   cooldown-ms=30 { zoom-in; }
    Mod+WheelScrollDown cooldown-ms=30 { zoom-out; }
}
```

These replace the stock workspace-scroll binds on those two keys.

### Animation

Level changes are animated with the `zoom` animation, see [Animations](./Configuration:-Animations.md).
