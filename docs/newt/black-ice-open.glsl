// Black ICE window-open animation: an ice-blue scan line sweeps down the new window and reveals
// it, like the Ghostty shader's focus-in sweep.
//
// niri reads window-open shaders inline, so this is the same code as the `custom-shader` in
// black-ice.kdl; edit either copy and paste it into the other.

vec4 open_color(vec3 coords_geo, vec3 size_geo) {
    if (coords_geo.x < 0.0 || coords_geo.x > 1.0 || coords_geo.y < 0.0 || coords_geo.y > 1.0)
        return vec4(0.0);

    float p = niri_clamped_progress;
    // The line ends a little past the bottom so it leaves cleanly.
    float edge = p * 1.08;

    vec3 coords_tex = niri_geo_to_tex * coords_geo;
    vec4 color = texture2D(niri_tex, coords_tex.st);

    // Revealed above the line, with a soft edge.
    color *= 1.0 - smoothstep(edge - 0.02, edge, coords_geo.y);

    // The line: about 3 px tall, fading out as the window finishes opening.
    float d = (coords_geo.y - edge) * size_geo.y / 3.0;
    float line = exp(-d * d) * (1.0 - p * p) * 0.9;
    color += vec4(0.0, 0.94, 1.0, 1.0) * line;

    return min(color, vec4(1.0));
}
