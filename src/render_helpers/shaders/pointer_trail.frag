precision highp float;

#if defined(DEBUG_FLAGS)
uniform float niri_tint;
#endif

uniform float niri_alpha;
uniform float niri_scale;

uniform vec2 niri_size;
varying vec2 niri_v_coords;

// Up to 32 trail points, four to a matrix: each column is (x, y, life, 0), where x and y are
// logical pixels from the element's corner and life is 1 at the pointer and 0 where it is gone.
uniform mat4 pts[8];
uniform float count;
uniform vec2 area_size;
uniform vec4 head_color;
uniform vec4 tail_color;
uniform float width;
// 0 = comet, 1 = ribbon, 2 = light cycle.
uniform float style;

float half_width(float life) {
    if (style < 0.5)
        return 0.5 * (1.0 + (width - 1.0) * life);
    return 0.25 * width;
}

// Color (premultiplied) of the stroke from a to b at p.
vec4 segment(vec4 a, vec4 b, vec2 p) {
    vec2 pa = p - a.xy;
    vec2 ba = b.xy - a.xy;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), 0.0001), 0.0, 1.0);
    float life = clamp(mix(a.z, b.z, h), 0.0, 1.0);
    float hw = half_width(life);
    float from_center = length(pa - ba * h);
    float d = from_center - hw;

    // Anti-aliased core, then a soft glow around it.
    float core = clamp(0.5 - d * niri_scale, 0.0, 1.0);
    float sigma = max(width * 0.6, 1.0);
    float outside = max(d, 0.0);
    float glow = 0.45 * exp(-(outside * outside) / (2.0 * sigma * sigma));
    vec4 tint = mix(tail_color, head_color, life);
    float alpha = max(core, glow) * life * tint.a;

    vec3 rgb = tint.rgb;
    if (style > 1.5) {
        // Light cycle: a white-hot line down the middle of the wall.
        float hot = clamp((hw * 0.4 - from_center) * niri_scale + 0.5, 0.0, 1.0);
        rgb = mix(rgb, vec3(0.9, 0.97, 1.0), hot * 0.9);
    }
    return vec4(rgb * alpha, alpha);
}

void main() {
    vec2 p = niri_v_coords * area_size;

    // Where segments overlap (the pointer doubling back), the most opaque one wins, so an
    // older, fainter segment never hides a newer one.
    vec4 color = vec4(0.0);
    vec4 prev = vec4(0.0);
    float idx = 0.0;
    for (int m = 0; m < 8; m++) {
        mat4 q = pts[m];
        for (int c = 0; c < 4; c++) {
            if (idx >= count)
                break;
            vec4 cur = c == 0 ? q[0] : (c == 1 ? q[1] : (c == 2 ? q[2] : q[3]));
            if (idx > 0.0) {
                vec4 s = segment(prev, cur, p);
                if (s.a > color.a)
                    color = s;
            }
            prev = cur;
            idx += 1.0;
        }
    }

    color = color * niri_alpha;

#if defined(DEBUG_FLAGS)
    if (niri_tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif

    gl_FragColor = color;
}
