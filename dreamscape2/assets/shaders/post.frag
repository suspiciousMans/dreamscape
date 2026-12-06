#version 330 core
// Composite: bloom, a touch of chromatic split, kaleidoscope (uExposure),
// posterize + dither, tint (flashes and fades).
in vec2 vUV;
out vec4 FragColor;
uniform sampler2D uSourceTex;
uniform sampler2D uBloomTex;
uniform float uBloomStrength;
uniform float uColorLevels;
uniform float uDitherStrength;
uniform vec3 uTintColor;
uniform float uTintStrength;
uniform float uTime;
uniform float uExposure;      // reused: kaleidoscope amount 0..1

float bayer(vec2 p) {
    ivec2 i = ivec2(mod(p, 4.0));
    int idx = i.x + i.y * 4;
    int m[16] = int[16](0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5);
    return float(m[idx]) / 16.0 - 0.5;
}

void main() {
    vec2 uv = vUV;
    if (uExposure > 0.5) {
        // Fold the frame into four mirrored quadrants.
        uv = 0.5 + abs(vUV - 0.5);
    }
    vec2 c = uv - 0.5;
    float r2 = dot(c, c);
    vec2 off = c * (0.0015 + r2 * 0.01);
    vec3 col;
    col.r = texture(uSourceTex, uv + off).r;
    col.g = texture(uSourceTex, uv).g;
    col.b = texture(uSourceTex, uv - off).b;
    col += texture(uBloomTex, uv).rgb * uBloomStrength;
    col = mix(col, uTintColor, uTintStrength);
    float d = bayer(gl_FragCoord.xy) * uDitherStrength;
    col = floor(col * uColorLevels + 0.5 + d) / uColorLevels;
    FragColor = vec4(max(col, 0.0), 1.0);
}
