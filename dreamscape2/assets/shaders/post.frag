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

// The picture's grade (src/look.rs). The pinned engine has no grade uniforms, so it rides in
// the screen overlay's alpha table, which the engine uploads as uOvRing[]:
//   0 saturation  1 contrast  2-4 tint rgb  5 vignette  6 grain  7 blur (pixels)  8 colour drift
uniform int uOvOn;
uniform float uOvRing[11];
float gr(int i, float neutral) { return uOvOn != 0 ? uOvRing[i] : neutral; }

float bayer(vec2 p) {
    ivec2 i = ivec2(mod(p, 4.0));
    int idx = i.x + i.y * 4;
    int m[16] = int[16](0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5);
    return float(m[idx]) / 16.0 - 0.5;
}

float hash(vec2 p) {
    p = fract(p * vec2(443.897, 441.423));
    p += dot(p, p.yx + 19.19);
    return fract((p.x + p.y) * p.x);
}

// Turn the hue about the grey axis.
vec3 hueTurn(vec3 c, float a) {
    float s = sin(a), k = cos(a);
    vec3 ax = vec3(0.57735);
    return c * k + cross(ax, c) * s + ax * dot(ax, c) * (1.0 - k);
}

// A soft blur: a spiral of taps `r` pixels wide.
vec3 blurred(vec2 uv, float r) {
    vec2 texel = 1.0 / vec2(textureSize(uSourceTex, 0));
    vec3 sum = texture(uSourceTex, uv).rgb;
    float n = 1.0;
    for (int i = 1; i < 14; i++) {
        float a = float(i) * 2.39996;
        float d = sqrt(float(i) / 14.0) * r;
        sum += texture(uSourceTex, uv + vec2(cos(a), sin(a)) * d * texel).rgb;
        n += 1.0;
    }
    return sum / n;
}

void main() {
    vec2 uv = vUV;
    if (uExposure > 0.5) {
        // Fold the frame into four mirrored quadrants.
        uv = 0.5 + abs(vUV - 0.5);
    }
    vec2 c = uv - 0.5;
    float r2 = dot(c, c);
    // Colours that wander pull the channels apart a little more.
    float sat = gr(0, 1.0), con = gr(1, 1.0), vig = gr(5, 0.0), grain = gr(6, 0.0), blur = gr(7, 0.0), drift = gr(8, 0.0);
    vec3 tint = uOvOn != 0 ? vec3(uOvRing[2], uOvRing[3], uOvRing[4]) : vec3(1.0);
    vec2 off = c * (0.0015 + r2 * 0.01) * (1.0 + drift * 5.0);
    vec3 col;
    if (blur > 0.05) {
        col = blurred(uv, blur);
    } else {
        col.r = texture(uSourceTex, uv + off).r;
        col.g = texture(uSourceTex, uv).g;
        col.b = texture(uSourceTex, uv - off).b;
    }
    col += texture(uBloomTex, uv).rgb * uBloomStrength;
    if (drift > 0.001) {
        col = hueTurn(col, drift * 0.55 * sin(uTime * 0.7 + r2 * 6.0));
    }
    float luma = dot(col, vec3(0.299, 0.587, 0.114));
    col = mix(vec3(luma), col, sat);
    col = (col - 0.5) * con + 0.5;
    col *= tint;
    col *= 1.0 - vig * smoothstep(0.08, 0.5, r2) * 1.6;
    if (grain > 0.001) {
        col += (hash(gl_FragCoord.xy + fract(uTime * 7.31) * 311.0) - 0.5) * grain * 0.42;
    }
    col = mix(col, uTintColor, uTintStrength);
    float d = bayer(gl_FragCoord.xy) * uDitherStrength;
    col = floor(col * uColorLevels + 0.5 + d) / uColorLevels;
    FragColor = vec4(max(col, 0.0), 1.0);
}
