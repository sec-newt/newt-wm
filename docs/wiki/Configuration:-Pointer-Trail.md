### Overview

The pointer trail draws a short glowing streak behind the mouse pointer while it moves.
Movement is easier to spot than a small arrow, so the trail helps you follow the pointer on a big or busy screen, and it looks good doing it.

There are three styles:

- **Comet** (default): thick at the pointer and tapering to nothing, cyan at the pointer fading into magenta.
- **Ribbon**: the same width end to end, following the exact path the pointer took.
- **Light cycle**: straight runs and square turns, like the wall behind a light cycle, with a white-hot line down the middle.

The trail is drawn inside the zoom, so it is magnified with the screen.
It only appears on your screen, never in screenshots or screencasts.
It stays off while animations are off (`animations { off; }`) and while the pointer is hidden.

### Cost

None while the pointer is still: the trail fades out within a fraction of a second and then nothing extra is drawn.
While the pointer moves, it is one extra shader pass over the area the trail covers.

### Configuration

The trail is on by default. To change it:

```kdl
pointer-trail {
    // Turn it off entirely.
    // off

    // "comet" (default), "ribbon" or "light-cycle".
    style "comet"

    // Color at the pointer, and the color the trail fades into at its far end.
    color "#00f0ff"
    tail-color "#ff2bd6"

    // Thickness at the pointer, in logical pixels (1 to 64). The ribbon and light cycle draw a
    // line half this wide, with the same glow.
    width 9

    // How long the trail lasts, in milliseconds (50 to 5000). By default it depends on the
    // style: comet 320, ribbon 500, light cycle 600.
    // length-ms 400
}
```

For a single-color trail, set `tail-color` to the same color as `color`.

### Actions

`toggle-pointer-trail` turns the trail off and back on until newt-wm restarts, without editing the config:

```kdl
binds {
    Mod+Alt+L { toggle-pointer-trail; }
}
```

```sh
niri msg action toggle-pointer-trail
```

### Limits

- The trail is drawn from up to 32 points. A very long trail (a big `length-ms` with fast movement) is smoothed to fit.
- A pointer warp (for example, `warp-mouse-to-focus`) draws a straight streak from where the pointer was to where it lands.
- Changing `style` while the trail is showing starts it over.
