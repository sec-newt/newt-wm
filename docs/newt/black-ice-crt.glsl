// Black ICE CRT: the built-in CRT look, as a starting point for your own.
//
// Use it with
//
//     screen-filter {
//         crt {
//             custom-shader "~/.config/niri/black-ice-crt.glsl"
//         }
//     }
//
// The shader is re-read whenever the config reloads. After editing it, save the config file or
// run `niri msg action load-config-file`. If it fails to compile, niri keeps the built-in look
// and shows an error; the details are in the niri log (journalctl --user -u niri).
//
// What you can use (GLSL ES 1.00):
//
//   vec4 newt_sample(vec2 screen_uv)  the screen colour at a place on the screen, 0..1 corner to
//                                     corner (premultiplied alpha). Works under zoom and rotation.
//   gl_FragCoord.xy                   this pixel on the panel, in pixels.
//
//   uniform vec2  screen_px           screen size in pixels
//   uniform float curve               0 in flat mode; curved mode has already bent screen_uv
//   uniform float scanlines, scan_px, mask, chroma, glow, glow_px, vignette
//   uniform vec3  crt_tint            the `crt {}` settings, so the config still tunes your look
//
// Invert and dim are applied after your function, so they always work.
//
// screen_uv: this pixel's place on the screen (after curvature), 0..1.
// screen_px: the screen size in pixels.
// Return a premultiplied colour; invert and dim are applied afterwards.
vec4 newt_crt(vec2 screen_uv, vec2 screen_px) {
    vec2 from_c = screen_uv - 0.5;
    vec2 px = 1.0 / screen_px;

    // Colour split: 0 at the centre, `chroma` px at the edges.
    vec2 off = from_c * 2.0 * chroma * px;
    vec4 base = newt_sample(screen_uv);
    vec3 col = vec3(newt_sample(screen_uv + off).r, base.g, newt_sample(screen_uv - off).b);

    // Phosphor glow, added only where the screen is dark.
    if (glow > 0.0) {
        vec3 g = vec3(0.0);
        for (int i = 0; i < 8; i++) {
            float a = float(i) * 0.7854;
            g += newt_sample(screen_uv + vec2(cos(a), sin(a)) * glow_px * px).rgb;
        }
        g /= 8.0;
        float l = dot(col, vec3(0.299, 0.587, 0.114));
        col += g * glow * (1.0 - l);
    }

    // Scanlines and aperture grille, on the panel's own pixel rows and columns.
    vec2 fc = gl_FragCoord.xy;
    col *= 1.0 - scanlines * (0.5 + 0.5 * cos(fc.y * 6.2832 / scan_px));
    if (mask > 0.0) {
        float s = mod(floor(fc.x), 3.0);
        vec3 m = s < 0.5 ? vec3(1.0, 1.0 - mask, 1.0 - mask)
               : s < 1.5 ? vec3(1.0 - mask, 1.0, 1.0 - mask)
                         : vec3(1.0 - mask, 1.0 - mask, 1.0);
        col *= m;
    }

    // Vignette, plus a soft rounded edge on the glass when curved.
    float v = 1.0 - vignette * dot(from_c * 1.4, from_c * 1.4);
    if (curve > 0.0) {
        vec2 e = smoothstep(vec2(0.0), vec2(0.012), screen_uv)
               * smoothstep(vec2(0.0), vec2(0.012), 1.0 - screen_uv);
        v *= e.x * e.y;
    }
    col *= v * crt_tint;

    // Colours are premultiplied, so they can't exceed alpha.
    return vec4(clamp(col, 0.0, base.a), base.a);
}
