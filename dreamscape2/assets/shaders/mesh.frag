#version 330 core
in vec3 vLit;
in vec3 vNormal;
noperspective in vec2 vUV;
in float vFog;
in vec3 vWorld;
out vec4 FragColor;

uniform vec4 uColor;
uniform vec3 uAccent;
uniform vec3 uFogColor;
uniform float uEmissive;
uniform float uTime;
uniform int uPattern;      // 0 = none; the texture of this dream's surfaces
uniform float uPatternAmt; // 0 = flat colour (props, foes), 1 = full pattern
uniform float uGlow;       // theme glow 0..1
uniform vec4 uSpot;        // sight pool: x, z, radius, strength
uniform vec3 uWarp;        // per-dream texture warp: amount, frequency, phase

float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}

// Returns (pattern brightness, accent amount).
vec2 pattern(vec2 q, int id) {
    float t = uTime;
    if (id == 1) { return vec2(0.82 + 0.3 * mod(floor(q.x) + floor(q.y), 2.0), 0.0); }
    if (id == 2) { return vec2(0.85 + 0.25 * step(0.5, fract(q.x * 0.5)), 0.0); }
    if (id == 3) { vec2 g = abs(fract(q) - 0.5); float l = step(0.46, max(g.x, g.y)); return vec2(0.9, l); }
    if (id == 4) { float d = abs(fract(q.x + q.y) - 0.5) + abs(fract(q.x - q.y) - 0.5); return vec2(0.8 + 0.3 * step(0.5, d), 0.0); }
    if (id == 5) { return vec2(0.65 + 0.7 * noise(q * 1.7 + t * 0.05), 0.0); }
    if (id == 6) { float row = floor(q.y); return vec2(0.78 + 0.35 * hash(vec2(floor(q.x + row * 0.37), row)), step(0.94, fract(q.y))); }
    if (id == 7) { vec2 f = fract(q); float edge = step(0.93, max(f.x, f.y)); return vec2(0.95 - 0.2 * edge + 0.1 * sin((q.x + q.y) * 2.0 + t), 0.0); }
    if (id == 8) {
        float n = noise(q * 1.3);
        float vein = smoothstep(0.06, 0.0, abs(n - 0.5)) * (0.6 + 0.4 * sin(t * 2.0 + q.x));
        return vec2(0.75 + 0.3 * noise(q * 3.0), vein);
    }
    if (id == 9) { float r = length(fract(q * 0.5) - 0.5); float ring = smoothstep(0.06, 0.0, abs(fract(r * 6.0 - t * 0.5) - 0.5) - 0.38); return vec2(0.85, ring); }
    if (id == 10) {
        vec2 c = fract(q * 0.5) - 0.5; float a = atan(c.y, c.x); float r = length(c);
        float pet = smoothstep(0.03, 0.0, abs(r - 0.28 - 0.1 * sin(a * 6.0 + t * 0.4)));
        return vec2(0.8 + 0.25 * step(0.25, r), pet);
    }
    if (id == 11) { vec2 f = fract(q); float d = abs(f.x - 0.5) + abs(f.y - 0.5); return vec2(0.75 + 0.5 * step(0.5, d), step(d, 0.12)); }
    if (id == 12) { vec2 f = fract(q) - 0.5; float dot_ = smoothstep(0.2, 0.15, length(f)); return vec2(0.85, dot_ * (0.5 + 0.5 * sin(t * 2.0 + q.x * 2.0))); }
    if (id == 13) { // swirl
        vec2 c = fract(q * 0.35) - 0.5; float v = sin(atan(c.y, c.x) * 3.0 + length(c) * 14.0 - t * 0.5);
        return vec2(0.78 + 0.3 * step(0.0, v), smoothstep(0.1, 0.0, abs(v)));
    }
    if (id == 14) { // eyes
        vec2 f = fract(q * 0.5) - 0.5; float lid = 0.2 * (1.0 - pow(abs(f.x) * 2.0, 2.0));
        float inside = step(abs(f.y), lid) * step(abs(f.x), 0.5);
        float rim = step(abs(abs(f.y) - lid), 0.02) * step(abs(f.x), 0.5);
        float pupil = smoothstep(0.08, 0.05, length(f)) * inside;
        return vec2(0.78 + 0.3 * inside, max(pupil, rim * 0.7));
    }
    if (id == 15) { // kaleido
        vec2 p = abs(fract(q * 0.5) - 0.5);
        float v = sin(p.x * 22.0) + sin(p.y * 22.0) + sin((p.x + p.y) * 15.0 + t * 0.6);
        return vec2(0.78 + 0.16 * v, step(1.9, v));
    }
    if (id == 16) { // cobweb
        vec2 c = fract(q * 0.5) - 0.5; float a = atan(c.y, c.x); float r = length(c);
        float spoke = step(0.46, abs(fract(a * 1.2732) - 0.5));
        float ring = step(0.44, abs(fract(r * 5.0) - 0.5)) * step(r, 0.5);
        return vec2(0.85, max(spoke * step(r, 0.5), ring) * 0.55);
    }
    if (id == 17) { // tunnel
        float r = length(fract(q * 0.3) - 0.5); float k = fract(0.5 / (r + 0.1) - t * 0.3);
        return vec2(0.6 + 0.5 * k, step(0.93, k));
    }
    if (id == 18) { // faces
        vec2 f = fract(q * 0.5) - 0.5;
        float eyes = step(length(vec2(abs(f.x) - 0.14, f.y - 0.1)), 0.05);
        float mouth = step(abs(f.y + 0.12 - 0.9 * f.x * f.x), 0.022) * step(abs(f.x), 0.2);
        float head = step(length(f), 0.36);
        return vec2(0.78 + 0.18 * head, max(eyes, mouth) * head);
    }
    if (id == 20) { // marble: two big colours melting into each other
        float v = sin(q.x * 1.3 + 2.2 * sin(q.y * 0.9 + t * 0.15)) + sin(q.y * 1.1 + 2.2 * sin(q.x * 0.8 - t * 0.12));
        float ring = smoothstep(0.12, 0.0, abs(fract(v * 0.8) - 0.5) - 0.38);
        return vec2(0.85 + 0.15 * ring, smoothstep(-0.15, 0.15, v));
    }
    if (id == 19) { // cells
        vec2 g = q * 0.6; vec2 i = floor(g); vec2 fp = fract(g); float d1 = 9.0, d2 = 9.0;
        for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
            vec2 o = vec2(x, y); vec2 pt = vec2(hash(i + o), hash(i + o + 7.3)); float d = length(o + pt - fp);
            if (d < d1) { d2 = d1; d1 = d; } else if (d < d2) { d2 = d; }
        }
        return vec2(0.72 + 0.35 * d1, step(d2 - d1, 0.06));
    }
    return vec2(1.0, 0.0);
}

void main() {
    vec3 base = uColor.rgb;
    vec3 emis = vec3(0.0);
    vec2 pa = vec2(1.0, 0.0);
    if (uPattern > 0 && uPatternAmt > 0.0) {
        // Floors read from above, walls from the side.
        vec2 q = abs(vNormal.y) > 0.5 ? vWorld.xz * 0.5 : (abs(vNormal.x) > 0.5 ? vWorld.zy * 0.5 : vWorld.xy * 0.5);
        if (uWarp.x > 0.0) {
            q += uWarp.x * vec2(sin(q.y * uWarp.y + uWarp.z + uTime * 0.2), cos(q.x * uWarp.y * 0.9 + uWarp.z * 1.3 + uTime * 0.17)) * 1.4;
        }
        pa = pattern(q, uPattern);
        pa.x = mix(1.0, pa.x, uPatternAmt);
        pa.y *= uPatternAmt;
    }
    base *= pa.x;
    float n = hash(floor(vUV * 5.0) + floor(vWorld.xy + vWorld.zz));
    base *= 0.93 + 0.14 * n;
    base = mix(base, uAccent, pa.y * 0.75);
    emis += uAccent * pa.y * (0.4 + uGlow);
    vec3 col = base * vLit + base * uEmissive + emis;
    col = mix(col, uFogColor, vFog);
    if (uSpot.w > 0.0) {
        float pool = 1.0 - smoothstep(uSpot.z * 0.45, uSpot.z, distance(vWorld.xz, uSpot.xy));
        col *= mix(1.0 - uSpot.w, 1.0, pool);
    }
    FragColor = vec4(col, uColor.a);
}
