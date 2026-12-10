#version 330 core
// Dream sky: a two-colour gradient, drifting cloud banks and stars.
in vec2 vClipPos;
out vec4 FragColor;
uniform mat4 uInvViewProj;
uniform vec3 uHorizon;
uniform vec3 uZenith;
uniform float uTime;
uniform float uStars;

float hash(vec3 p) {
    p = fract(p * 0.3183099 + 0.1);
    p *= 17.0;
    return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
}
float hash2(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash2(i), hash2(i + vec2(1, 0)), f.x), mix(hash2(i + vec2(0, 1)), hash2(i + vec2(1, 1)), f.x), f.y);
}

void main() {
    vec4 nearP = uInvViewProj * vec4(vClipPos, -1.0, 1.0);
    vec4 farP = uInvViewProj * vec4(vClipPos, 1.0, 1.0);
    vec3 dir = normalize(farP.xyz / farP.w - nearP.xyz / nearP.w);
    float t = clamp(dir.y * 0.5 + 0.5, 0.0, 1.0);
    vec3 col = mix(uHorizon, uZenith, pow(t, 0.7));
    vec3 sp = floor(dir * 160.0);
    float s = hash(sp);
    float star = step(0.995, s) * (0.5 + 0.5 * sin(uTime * 1.2 + s * 60.0));
    col += vec3(0.9) * star * uStars;
    // Slow clouds.
    vec2 cp = dir.xz / max(abs(dir.y) + 0.35, 0.2);
    float c = noise(cp * 2.2 + vec2(uTime * 0.02, 0.0)) * 0.6 + noise(cp * 5.0 - vec2(0.0, uTime * 0.03)) * 0.4;
    col = mix(col, uHorizon * 1.25 + 0.05, smoothstep(0.52, 0.85, c) * 0.35);
    FragColor = vec4(col, 1.0);
}
