### Overview

The focus highlight draws a bold outline around whatever has keyboard focus inside the focused window: a button, a checkbox, a text field, a list row.
It's like ZoomText's focus enhancement. When you move with Tab or the arrow keys, you can find the focused control at a glance, even when the app's own focus outline is faint or the screen is magnified.

The outline is drawn over the window wherever it is, and follows the window when it scrolls or moves.
It's drawn inside the zoom, so it's magnified with the screen and stays sharp.
It only appears on your screen, never in screenshots or screencasts.
When you're zoomed in, the view also pans so the focused control stays in sight.

The window's own focus ring and border show which *window* is focused; the focus highlight shows which *control* inside it is.

### Setting it up

`newt-caret` reports where the focused control is.
It's the same helper that keeps the text caret in view while zoomed in (see [Zoom](./Configuration:-Zoom.md)).
Build it and start it with your session:

```sh
cargo build --release -p newt-caret
cp target/release/newt-caret ~/.local/bin/
```

```kdl
spawn-at-startup "newt-caret"
```

With `newt-caret` running, the highlight works without any settings.
To change how it looks:

```kdl
focus-highlight {
    // Turn it off entirely.
    // off

    // "outline" (default): a frame around the control.
    // "underline": a bar under it.
    // "block": a see-through block over it.
    shape "outline"

    color "#ffb340"

    // Line thickness of the outline and underline, in logical pixels (1 to 32).
    width 4

    // Gap between the control and the highlight, in logical pixels (0 to 64).
    padding 3

    // Only show it while the screen is zoomed in.
    // only-when-zoomed

    // Hide it as soon as the mouse moves; it comes back the next time focus moves.
    // keyboard-only

    // When zoomed in, pan the view to the focused control (on by default).
    // zoom-follow false
    // It doesn't pan while you're using the mouse; see "Follow the text caret" in Zoom.
}
```

### Actions

`toggle-focus-highlight` turns the highlight off and back on until newt-wm restarts, without editing the config:

```kdl
binds {
    Mod+Alt+H { toggle-focus-highlight; }
}
```

`focus-highlight` and `focus-highlight-clear` are what `newt-caret` sends.
Other tools can use them too; the rectangle is relative to the focused window's surface, as toolkits report it:

```sh
niri msg action focus-highlight --id 12 --x 40 --y 96 --width 150 --height 34
niri msg action focus-highlight-clear
```

`focus-highlight-clear --id 12` only removes the outline if it belongs to that window.
Add `--refresh` to `focus-highlight` for a new look at a control already reported: it moves a visible outline but leaves one hidden by the pointer (`keyboard-only`) hidden.

Add `--no-follow` to draw it without panning the zoom.
Add `--from-geometry` when the rectangle counts from the window's visible edge rather than its surface; GTK 4 apps report it that way, while GTK 3 and Qt include any shadow the app draws around itself.

Some apps don't count in logical pixels.
Pass `--app-width` and `--app-height`, the size the app says its window has, and the rectangle is scaled to the window's real size; this is for apps with their own text scaling, such as Qt with `QT_FONT_DPI` set.
Pass `--pixels` when the rectangle is in the monitor's physical pixels, as Chromium reports web pages.
`newt-caret` does this by itself.

### Limits

- Qt apps that draw their own title bar (without `prefer-no-csd`) leave it out of the positions they report, so their outline sits too high by the height of the title bar.
- It works with apps that support accessibility: GTK, Qt, Firefox, Chromium and LibreOffice. Electron apps such as Discord and VS Code only report their controls with their accessibility switch on (`--force-renderer-accessibility`).
- Open menus and the drop-down lists of combo boxes aren't outlined yet: their items are laid out in a separate popup, and newt-caret can't place them on the window. While focus is in such a menu, the highlight is hidden.
- In GTK lists and trees (such as a file chooser's sidebar), the whole row is outlined across the list. GTK reports a row's cell a little to the right of its text, so outlining just the cell wouldn't line up.
- When a window's own focus moves to its main area, some apps report the whole window as focused. The highlight skips anything that covers nearly the whole window.
- When a window changes size, newt-caret looks at the focused control again and moves the outline with it, as when a dialog grows after it opens. It also looks again a few times in the 2.5 seconds after each focus change, for apps that lay themselves out late. These are a handful of small accessibility calls per focus change, and none while nothing happens.
- If the app scrolls the focused control without moving focus or resizing the window, the outline stays where the control was until focus moves again.
- Set `NEWT_CARET_DEBUG=1` when starting `newt-caret` to print each position it sends.
