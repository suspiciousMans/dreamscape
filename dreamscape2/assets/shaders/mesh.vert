#version 330 core
// Dreamscape mesh shader: PS2-style per-vertex light, vertex snapping,
// affine UVs, linear fog, breathing walls and the rise-out-of-the-puddle
// entrance of every dream.
layout(location = 0) in vec3 aPos;
layout(location = 1) in vec3 aNormal;
layout(location = 2) in vec2 aUV;
layout(location = 3) in vec3 aColor;

uniform mat4 uModel;
uniform mat4 uView;
uniform mat4 uProj;
uniform vec4 uColor;
uniform vec3 uSun;             // direction toward the light
uniform vec3 uSunColor;
uniform vec3 uAmbient;
uniform vec4 uLightPos[12];    // xyz, radius
uniform vec3 uLightCol[12];
uniform int uLightCount;
uniform vec2 uSnap;
uniform float uFogStart;
uniform float uFogEnd;
uniform float uFogCap;
uniform float uBreathe;        // wall breathing amount
uniform float uRise;           // 0..1: how much of the dream has risen
uniform float uTime;
uniform float uPulse;          // beat pulse 0..1
uniform float uEmissive;
uniform int uStyle;            // mood look: 0 dream, 1 psx, 2 toon, 3 noir, 4 lightmapped, 5 pixel
uniform float uStyleK;         // how strongly it shows (the lore act clears it)

out vec3 vLit;
out vec3 vNormal;
noperspective out vec2 vUV;
out float vFog;
out vec3 vWorld;
noperspective out vec3 vWorldA; // psx: texture coordinates that swim

float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }

void main() {
    vec4 world = uModel * vec4(aPos, 1.0);
    vec3 n = normalize(mat3(uModel) * aNormal);
    if (uBreathe > 0.0) {
        world.xyz += n * sin(world.x * 0.55 + world.z * 0.4 + uTime * 1.4) * uBreathe * 0.22;
    }
    if (uRise < 1.0) {
        world.y -= (1.0 - uRise) * (2.0 + hash(floor(world.xz * 0.5)) * 7.0);
    }
    vec4 view = uView * world;
    vec4 clip = uProj * view;
    if (uSnap.x > 0.0) {
        vec2 ndc = clip.xy / clip.w;
        ndc = floor(ndc * uSnap * 0.5 + 0.5) / (uSnap * 0.5);
        clip.xy = ndc * clip.w;
    }
    gl_Position = clip;

    vec3 L = normalize(uSun);
    float sun = max(dot(n, L), 0.0);
    if (uStyle == 4) {
        // Half-Lambert: shadows never go black, like baked light.
        float h = dot(n, L) * 0.5 + 0.5;
        sun = mix(sun, h * h, uStyleK);
    }
    vec3 lit = uAmbient + uSunColor * sun;
    for (int i = 0; i < uLightCount; i++) {
        vec3 d = uLightPos[i].xyz - world.xyz;
        float dist = length(d);
        float att = clamp(1.0 - dist / uLightPos[i].w, 0.0, 1.0);
        att *= att;
        float ndl = max(dot(n, d / max(dist, 0.001)), 0.0) * 0.7 + 0.3;
        lit += uLightCol[i] * att * ndl;
    }
    if (uStyle == 4) {
        // A Gouraud Blinn highlight from the sun, plus a lifted ambient.
        vec3 cam = -transpose(mat3(uView)) * uView[3].xyz;
        vec3 hv = normalize(L + normalize(cam - world.xyz));
        float spec = pow(max(dot(n, hv), 0.0), 24.0);
        // Kept faint: on a big flat floor a Gouraud highlight smears into a white band.
        lit = mix(lit, lit * 1.1 + 0.04 + uSunColor * spec * 0.16, uStyleK);
    }
    vLit = lit * (1.0 + uPulse * 0.25);
    vNormal = n;
    vUV = aUV;
    vWorld = world.xyz;
    vWorldA = world.xyz;
    float dist = length(view.xyz);
    vFog = min(clamp((dist - uFogStart) / max(uFogEnd - uFogStart, 0.01), 0.0, 1.0), uFogCap);
}
