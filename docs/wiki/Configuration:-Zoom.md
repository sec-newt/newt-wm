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
}
```

### Actions

- `zoom-in`: increase the zoom level by `step`, up to `max`.
- `zoom-out`: decrease the zoom level by `step`, down to 1.0.
- `zoom-reset`: return to level 1.0.
- `set-zoom <level>`: set an exact zoom level, clamped to 1.0 through `max`. Integers work too, e.g. `set-zoom 4`.
  In config binds the level must be between 1 and 100, or the config fails to parse; an accepted level is then clamped to `max`.
  From the command line (`niri msg action set-zoom <level>`) any number is accepted and clamped to 1.0 through `max`.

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
