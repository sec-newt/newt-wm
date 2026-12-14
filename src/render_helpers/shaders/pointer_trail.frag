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

// Signed distance to the stroke from a to b, and the life at the closest point.
void segment(vec4 a, vec4 b, vec2 p, inout float best, inout float best_life) {
    vec2 pa = p - a.xy;
    vec2 ba = b.xy - a.xy;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), 0.0001), 0.0, 1.0);
    float life = mix(a.z, b.z, h);
    float d = length(pa - ba * h) - half_width(life);
    if (d < best) {
        best = d;
        best_life = life;
    }
}

void main() {
    vec2 p = niri_v_coords * area_size;

    float best = 1.0e9;
    float best_life = 0.0;
    vec4 prev = vec4(0.0);
    float idx = 0.0;
    for (int m = 0; m < 8; m++) {
        mat4 q = pts[m];
        for (int c = 0; c < 4; c++) {
            if (idx >= count)
                break;
            vec4 cur = c == 0 ? q[0] : (c == 1 ? q[1] : (c == 2 ? q[2] : q[3]));
            if (idx > 0.0)
                segment(prev, cur, p, best, best_life);
            prev = cur;
            idx += 1.0;
        }
    }

    float life = clamp(best_life, 0.0, 1.0);
    // Anti-aliased core, then a soft glow around it.
    float core = clamp(0.5 - best * niri_scale, 0.0, 1.0);
    float sigma = max(width * 0.6, 1.0);
    float outside = max(best, 0.0);
    float glow = 0.45 * exp(-(outside * outside) / (2.0 * sigma * sigma));
    float a = max(core, glow) * life;

    vec3 rgb = mix(tail_color.rgb, head_color.rgb, life);
    if (style > 1.5) {
        // Light cycle: a white-hot line down the middle of the wall.
        float from_center = best + half_width(life);
        float hot = clamp((half_width(life) * 0.4 - from_center) * niri_scale + 0.5, 0.0, 1.0);
        rgb = mix(rgb, vec3(0.9, 0.97, 1.0), hot * 0.9);
    }

    vec4 color = vec4(rgb * a, a) * niri_alpha;

#if defined(DEBUG_FLAGS)
    if (niri_tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif

    gl_FragColor = color;
}
