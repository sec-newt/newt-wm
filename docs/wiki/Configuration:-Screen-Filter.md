The `screen-filter` config section configures whole-screen invert, dim and the CRT effect.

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

### CRT

The `crt` block draws the screen like a CRT monitor: scanlines, an RGB aperture grille, a phosphor glow on dark areas, a colour split towards the edges (the centre stays sharp), corner darkening and a tint.
The `curved` mode also bends the screen like the glass of a tube, with a black bezel at the corners.

Like the rest of the screen filter, it is drawn on the display only, so screenshots and screencasts never include it.
It stays put under [zoom](./Configuration:-Zoom.md): scanlines stay `scanline-spacing` screen pixels apart at any zoom level.
Invert and dim still apply on top of it.

The defaults:

```kdl
screen-filter {
    crt {
        mode "off"            // "off", "flat" or "curved" at startup
        curve 0.035           // barrel bend, curved mode only
        scanlines 0.16        // scanline depth, 0 = none
        scanline-spacing 3    // pixels between scanlines
        mask 0.07             // RGB aperture-grille stripes, 0 = none
        chroma 1.6            // colour split at the edges, in pixels
        glow 0.22             // phosphor glow on dark areas, 0 = none
        glow-radius 3         // in pixels
        vignette 0.3          // corner darkening, 0 = none
        tint "#f7ffff"        // multiplied over the screen
        // custom-shader "~/.config/niri/crt.glsl"
    }
}
```

Actions:

- `toggle-crt`: cycles flat, curved, off.
- `crt-off`: turns it off.
- `set-crt-mode <off|flat|curved>`: sets a mode, also as `niri msg action set-crt-mode curved`.

```kdl
binds {
    Mod+Alt+C { toggle-crt; }
}
```

#### Custom CRT shader

`custom-shader` replaces the built-in look with your own GLSL: a path (absolute or starting with `~`) or the source itself.
The shader defines one function:

```glsl
vec4 newt_crt(vec2 screen_uv, vec2 screen_px) {
    // newt_sample() reads the screen at a place on it, 0..1 from corner to corner.
    vec4 c = newt_sample(screen_uv);
    // Green phosphor.
    float l = dot(c.rgb, vec3(0.299, 0.587, 0.114));
    return vec4(0.0, l, 0.0, c.a);
}
```

It gets the `crt {}` settings as uniforms (`scanlines`, `scan_px`, `mask`, `chroma`, `glow`, `glow_px`, `vignette`, `crt_tint`, `curve`), so the config can still tune it.
In the curved mode the screen is bent before your function runs.
Colours are premultiplied, and invert and dim are applied after your function.
[`docs/newt/black-ice-crt.glsl`](https://github.com/sec-newt/newt-wm/blob/newt/docs/newt/black-ice-crt.glsl) is the built-in look written as a custom shader, as a starting point.

The shader is read again on every config reload.
If it can't be read or doesn't compile, niri keeps the built-in look and shows an error notification; the compiler message is in the niri log.

### Config reloads

The runtime toggles survive config reloads.
A reload that changes `screen-filter { invert }` or `crt { mode }` applies the new value.

### Related effects

Dimming inactive windows and flashing the focused window are configured in the layout section, see [`dim-inactive`](./Configuration:-Layout.md#dim-inactive) and [`focus-flash`](./Configuration:-Layout.md#focus-flash).
