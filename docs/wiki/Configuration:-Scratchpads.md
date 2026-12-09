Scratchpads are named groups of windows that you show and hide together, like Sway's scratchpad or Hyprland's special workspaces.
They are good for a drop-down terminal, a notes window or a chat app that you want one key away.

A scratchpad needs no declaration.
It is created the first time you use its name, and an empty scratchpad is harmless.
Scratchpads are shared across monitors.

```kdl
binds {
    Mod+S       { toggle-scratchpad "magic"; }
    Mod+Shift+S { move-window-to-scratchpad "magic"; }

    Mod+Ctrl+Return { toggle-scratchpad "terminal"; }
}
```

### Actions

- `move-window-to-scratchpad "name"`: put the focused window in the scratchpad.
  Use `id=N` to pick a window by id instead (ids come from `niri msg windows`).
  - If the scratchpad is hidden, the window is hidden with it.
  - If the scratchpad is shown, the window joins it as a floating window, in place.
- `toggle-scratchpad "name"`:
  - **Hidden:** shows its windows as floating on the active monitor's active workspace, at their last floating size and position, and focuses the most recently focused one.
  - **Shown, with all its windows on the active workspace:** hides them all.
  - **Shown, but elsewhere** (another workspace or monitor): brings them to the active workspace and focuses them.

Hiding the focused window moves focus the way closing it would.

### Leaving a scratchpad

A shown scratchpad window stops being a member when it stops floating (`toggle-window-floating`, `move-window-to-tiling`), or when it closes.
This is checked when the scratchpad is next used.

Moving a shown scratchpad window to another workspace does not remove it from the scratchpad.
It stays a member, and the next `toggle-scratchpad` brings it back to the active workspace along with the rest.

Minimizing a window that is shown in a scratchpad takes it out of the scratchpad first.
A window that is hidden in a scratchpad cannot be minimized.

### Focusing a hidden window

Anything that activates a window hidden in a scratchpad shows its scratchpad first and focuses that window.
That covers a taskbar click (wlr-foreign-toplevel `activate`), `niri msg action focus-window --id N`, an app activation request that niri honours, and `focus-window-previous`. The recent windows switcher does not list windows hidden in a scratchpad.

### Starting in a scratchpad

The [`open-in-scratchpad`](./Configuration:-Window-Rules.md#open-in-scratchpad) window rule maps a new window straight into a scratchpad.
If that scratchpad is hidden, the window starts hidden.
If it is shown, the window joins it as a visible floating window.
Pair it with `spawn-at-startup` for a drop-down terminal:

```kdl
window-rule {
    match app-id="^scratch-term$"

    open-in-scratchpad "terminal"
    open-floating true
    default-column-width { proportion 0.6; }
    default-window-height { proportion 0.5; }
}

spawn-at-startup "alacritty" "--class" "scratch-term"
```

### Scratchpads as overlays

The [`in-scratchpad`](./Configuration:-Window-Rules.md#in-scratchpad) matcher and the [`spotlight`](./Configuration:-Window-Rules.md#spotlight) rule turn a shown scratchpad into an overlay: the workspace behind it dims and blurs while the scratchpad is shown, and comes back when it hides.

```kdl
window-rule {
    match in-scratchpad=true

    spotlight {
        dim 0.55
        blur true
    }
    focus-ring {
        active-gradient from="#ff2bd6" via="#a855ff" to="#ff2bd6" angle=135
    }
}
```

### IPC

- Actions: `niri msg action toggle-scratchpad <NAME>` and `niri msg action move-window-to-scratchpad <NAME> [--id ID]`.
- `niri msg windows` prints `Scratchpad: "name"` for a window in a scratchpad, with `(hidden)` while it is hidden. A hidden window's workspace is `(none)`.
- In the JSON output, `scratchpad` is the name or `null`, and a hidden window has `workspace_id` set to `null`.
