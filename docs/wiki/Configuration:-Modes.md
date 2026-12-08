Modes are named sets of keybindings that you switch on and off at runtime, like Hyprland's submaps or i3's binding modes.
While a mode is on, only that mode's binds apply, so you can use bare keys such as `Left` or `T` without a modifier.

Define a mode with a `mode` node.
Here is a window-management mode:

```kdl
binds {
    Mod+D { enter-mode "window"; }
}

mode "window" {
    // Focus ring and active border colour while the mode is on.
    color "#39ff5a"

    // Stay on after a bind runs. Without this the mode is one-shot.
    sticky

    // Default true: general wheel, mouse button and touchpad scroll binds stay live.
    // keep-pointer-binds false

    binds {
        Left  { focus-column-left; }
        Right { focus-column-right; }
        F     { fullscreen-window; }

        // Leave the mode after this bind runs, even though the mode is sticky.
        "1" exit-mode=true { move-window-to-workspace 1; }
    }
}
```

Mode binds use the normal [bind syntax](./Configuration:-Key-Bindings.md), plus the `exit-mode=true` property.

### Options

- `color`: the colour that replaces the active colour of the focus ring and the border while the mode is on.
  It also overrides an active gradient. Inactive and urgent colours are untouched.
  A mode with no `color` keeps the normal colour.
- `sticky`: keep the mode on after one of its binds runs.
- `keep-pointer-binds`: whether general binds whose trigger is not a keyboard key (mouse wheel, mouse buttons, touchpad scroll) stay live inside the mode. Default `true`. They apply after the mode's own binds.
- `binds`: the mode's binds.

Mode names are unique.
If a name is defined more than once, the last definition wins.

### Actions

- `enter-mode "name"`: turn a mode on. Entering a mode while another is on replaces it.
  Entering an unknown name does nothing and logs a warning.
- `exit-mode`: turn the active mode off. It does nothing if no mode is on.

Both work from `niri msg action`, for example `niri msg action enter-mode window`.

### Behaviour inside a mode

- **Keyboard binds:** only the mode's binds apply. The general binds are not active.
  Switching virtual terminals and the power key still work, since they are hardcoded.
- **Pointer binds:** general wheel, mouse button and touchpad scroll binds apply after the mode's binds, unless the mode has `keep-pointer-binds false`.
  They never exit the mode.
- **Escape and Return** exit the mode, unless the mode binds them itself.
- **Any other key press that matches no bind** exits the mode, and the key press is swallowed.
  Pressing a modifier key alone (Shift, Ctrl, Alt, Super, ISO_Level3_Shift) never does this, so chords like `Shift+Left` work.
- **One-shot modes** (no `sticky`) exit after any of their own binds runs.
- **Sticky modes** exit only through an `exit-mode=true` bind, Escape or Return, the catchall, or the `exit-mode` action.
- A bind whose action enters another mode leaves that new mode on.

### Automatic exits

The mode turns off by itself when:

- the screen locks;
- the active mode no longer exists after a config reload (if it still exists, its new colour applies);
- the recent-windows (Alt-Tab) switcher opens, because its binds take over.

### IPC

`niri msg event-stream` prints `Mode changed: window` when a mode turns on and `Mode changed: none` when it turns off.
New event-stream clients receive the current mode right away, as the `ModeChanged { mode }` event.
