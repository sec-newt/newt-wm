#version 100

//_DEFINES_

#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif
// Texture offsets are measured in screen pixels and converted with the derivatives of
// v_coords, which already include zoom and the output transform.
#extension GL_OES_standard_derivatives : enable

precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif

uniform float alpha;
varying vec2 v_coords;

#if defined(DEBUG_FLAGS)
uniform float tint;
#endif

// Screen filter: 1.0 inverts the colours; brightness multiplies them.
uniform float invert;
uniform float brightness;

// CRT settings (see niri-config/src/crt.rs). Sizes are screen pixels.
uniform vec2 screen_px;      // framebuffer size
uniform float curve;         // 0 = flat
uniform float scanlines;
uniform float scan_px;
uniform float mask;
uniform float chroma;
uniform float glow;
uniform float glow_px;
uniform float vignette;
uniform vec3 crt_tint;

// This pixel's place on the screen before curvature, and the texture derivatives there.
vec2 frag_uv;
vec2 d_x;
vec2 d_y;

vec4 sample_tex(vec2 coords) {
    vec4 color = texture2D(tex, coords);
#if defined(NO_ALPHA)
    color = vec4(color.rgb, 1.0);
#endif
    return color;
}

// The screen's (premultiplied) colour at a screen position, 0..1 from corner to corner.
//
// Offsets go through the texture-coordinate derivatives, so a step of one screen pixel stays
// one screen pixel under zoom and output rotation.
vec4 newt_sample(vec2 screen_uv) {
    vec2 d = (screen_uv - frag_uv) * screen_px;
    return sample_tex(v_coords + d_x * d.x + d_y * d.y);
}

//_CRT_BODY_START_
// The built-in look. A `custom-shader` replaces everything between the markers with a
// function of the same signature; this one is a good starting point.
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
//_CRT_BODY_END_

void main() {
    d_x = dFdx(v_coords);
    d_y = dFdy(v_coords);
    frag_uv = gl_FragCoord.xy / screen_px;

    vec2 screen_uv = frag_uv;

    // Curved mode bends the screen before the look is drawn, in screen space so zoom doesn't
    // magnify it.
    if (curve > 0.0) {
        vec2 c = screen_uv * 2.0 - 1.0;
        c *= 1.0 + curve * dot(c, c);
        screen_uv = c * 0.5 + 0.5;
        if (screen_uv.x < 0.0 || screen_uv.y < 0.0 || screen_uv.x > 1.0 || screen_uv.y > 1.0) {
            // Outside the glass: the black bezel.
            gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0) * alpha;
            return;
        }
    }

    vec4 color = newt_crt(screen_uv, screen_px);

    // The screen filter's own steps always run last, so a custom CRT can't break them.
    if (invert > 0.5) {
        color.rgb = vec3(color.a) - color.rgb;
    }
    color.rgb = color.rgb * brightness;

    color = color * alpha;

#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif

    gl_FragColor = color;
}
