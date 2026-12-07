#version 100

//_DEFINES_

#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif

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

// 1.0 inverts the colors, 0.0 leaves them as is.
uniform float invert;
// Multiplier for the color channels (1.0 is unchanged).
uniform float brightness;

void main() {
    // Sample the texture.
    vec4 color = texture2D(tex, v_coords);
#if defined(NO_ALPHA)
    color = vec4(color.rgb, 1.0);
#endif

    // Colors are premultiplied, so invert against alpha rather than 1.0.
    if (invert > 0.5) {
        color.rgb = vec3(color.a) - color.rgb;
    }
    color.rgb = color.rgb * brightness;

    // Apply final alpha and tint.
    color = color * alpha;

#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif

    gl_FragColor = color;
}
