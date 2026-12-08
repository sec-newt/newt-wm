The `minimize` config section configures minimized windows.

Minimizing hides a window until you bring it back.
Focus moves the way it would if the window closed.
A floating window keeps its size and position.
A tiled window comes back as a new column of the same width; its height is worked out again, so a window that shared a column comes back full height.

```kdl
minimize {
    // Restore a window to the workspace it was minimized from, if that workspace
    // still exists (switching to it). Without this, windows restore onto the
    // active monitor's active workspace.
    restore-to-original-workspace
}
```

### Minimizing

A window gets minimized by any of these:

- the `minimize-window` action, for the focused window or, with `id=`, a specific one;
- the app itself, through the xdg-shell minimize request (for example a minimize button in client-side decorations);
- a taskbar, through wlr-foreign-toplevel-management (for example clicking the window in waybar's `wlr/taskbar`).

Minimizing an already minimized window does nothing.

### Restoring

- `restore-minimized` restores the most recently minimized window.
- `restore-window id=N` restores a specific minimized window. Window ids come from `niri msg windows`.
- Focusing a minimized window restores it first: `niri msg action focus-window --id N`, clicking it in a taskbar, choosing it in the [recent windows switcher](./Configuration:-Recent-Windows.md) (Alt+Tab), or an app activation request that niri honours.

By default a restored window goes onto the active monitor's active workspace.
A tiled window becomes a new column to the right of the active column.
A floating window goes back to its floating position, clamped onto the output it returns to.
The restored window is focused.

The recent windows switcher lists minimized windows in every scope, sorted by focus time like the others.

```kdl
binds {
    Mod+Page_Down { minimize-window; }
    Mod+Page_Up { restore-minimized; }
}
```

### Starting minimized

The [`open-minimized`](./Configuration:-Window-Rules.md#open-minimized) window rule maps a new window straight into the minimized list, without focusing it.

### IPC

`niri msg windows` prints `Minimized: yes` for a minimized window, and its workspace is `(none)`.
In the JSON output, `is_minimized` is `true` and `workspace_id` is `null`.

Taskbars using wlr-foreign-toplevel-management see the `minimized` state on the window's handle.
