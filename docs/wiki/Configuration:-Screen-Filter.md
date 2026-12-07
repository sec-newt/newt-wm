The `screen-filter` config section configures whole-screen invert and dim.

Both apply to every monitor and are shown on the display only.
Screenshots and screencasts always render without the filter.
They work together with [Zoom](./Configuration:-Zoom.md): an inverted, zoomed screen is inverted all the way to its edges.

Here are the available options along with their default values.

```kdl
screen-filter {
    // Start with the screen inverted.
    // Not set by default.
    // invert

    // Brightness of the screen while dimmed. Between 0 and 1.
    dim-brightness 0.35
}
```

### Actions

- `toggle-invert`: invert or un-invert the colors of every monitor.
- `toggle-screen-dim`: dim or undim every monitor.
- `screen-dim-on`: dim every monitor.
- `screen-dim-off`: undim every monitor.

The actions can be bound in `binds`, and they also work from the command line, for example `niri msg action screen-dim-on` from an idle script.
Dimming is an overlay and does not pause anything: a video keeps playing while the screen is dimmed.

```kdl
binds {
    Mod+Alt+I { toggle-invert; }
    Mod+Alt+Shift+I { toggle-screen-dim; }
}
```

### Config reloads

The runtime toggles survive config reloads.
A reload that changes `screen-filter { invert }` applies the new value.

### Related effects

Dimming inactive windows and flashing the focused window are configured in the layout section, see [`dim-inactive`](./Configuration:-Layout.md#dim-inactive) and [`focus-flash`](./Configuration:-Layout.md#focus-flash).
