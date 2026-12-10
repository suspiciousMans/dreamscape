//! Abstract composite models: small recipes that build intricate shapes out of
//! a handful of primitives (rings in gimbals, spinning totems, gem clusters,
//! spiral stairs, broken columns). Every recipe is a few draw calls so whole
//! dreams stay light enough for the web build.

use crate::gfx::*;
use dust_engine::glam::Vec3;
use dust_engine::glow;
use std::f32::consts::{FRAC_PI_2, TAU};

pub struct Kit<'a> {
    pub g: &'a Gfx,
    pub gl: &'a glow::Context,
}

pub fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn rnd(seed: f32, k: f32) -> f32 {
    ((seed * 12.9898 + k * 78.233).sin() * 43758.547).fract().abs()
}

impl<'a> Kit<'a> {
    pub fn d(&self, m: Mesh, at: Vec3, s: Vec3, yaw: f32, pitch: f32, roll: f32, look: &Look) {
        self.g.draw(self.gl, m, &xform_rot(at, s, yaw, pitch, roll), look);
    }

    /// Three rings turning in a gimbal around a core.
    pub fn gimbal(&self, at: Vec3, r: f32, t: f32, ring: &Look, thick: f32) {
        for k in 0..3 {
            let kf = k as f32;
            let s = r * (1.0 - kf * 0.18);
            self.d(Mesh::Torus, at, Vec3::new(s * 2.0, s * 2.0, thick), t * (0.5 + kf * 0.35) + kf * 1.1, kf * 1.05 + t * 0.2 * kf, 0.0, ring);
        }
    }

    /// Small things circling a centre on a tilted plane.
    pub fn orbit(&self, c: Vec3, r: f32, n: usize, t: f32, tilt: f32, m: Mesh, size: f32, look: &Look) {
        for k in 0..n {
            let a = k as f32 / n as f32 * TAU + t;
            let o = Vec3::new(a.cos() * r, a.sin() * r * tilt.sin(), a.sin() * r * tilt.cos());
            self.d(m, c + o, Vec3::splat(size), a * 2.0, a, 0.0, look);
        }
    }

    /// A gem core caged in gimbal rings with satellites: the default "orb".
    pub fn orrery(&self, at: Vec3, s: f32, t: f32, core: [f32; 3], ring: [f32; 3], e: f32) {
        self.d(Mesh::Gem, at, Vec3::splat(s * 0.7), t * 0.7, t * 0.4, 0.0, &Look::glow(core, e * 1.3));
        self.gimbal(at, s * 0.75, t, &Look::glow(ring, e * 0.6), s * 0.18);
        self.orbit(at, s * 1.15, 3, t * 1.3, 0.5, Mesh::Octahedron, s * 0.16, &Look::glow(core, e * 1.5));
    }

    /// A stack of different shapes, each turned a little further, rising from `at`.
    pub fn totem(&self, at: Vec3, h: f32, w: f32, t: f32, seed: f32, col: [f32; 3], acc: [f32; 3]) {
        let n = 4;
        let step = h / n as f32;
        for i in 0..n {
            let fi = i as f32;
            let k = rnd(seed, fi);
            let y = step * (fi + 0.5);
            let ww = w * (1.0 - fi * 0.13) * (0.8 + 0.4 * k);
            let yaw = t * (0.15 + 0.1 * fi) * if i % 2 == 0 { 1.0 } else { -1.0 } + k * 6.0;
            let c = lerp3(col, acc, fi / n as f32 * 0.6);
            let m = [Mesh::Gem, Mesh::Cube, Mesh::Octahedron, Mesh::Cylinder][((k * 4.0) as usize + i) % 4];
            let s = match m {
                Mesh::Cube => Vec3::new(ww * 0.75, step * 0.7, ww * 0.75),
                Mesh::Cylinder => Vec3::new(ww, step * 0.5, ww),
                _ => Vec3::new(ww, step * 0.95, ww),
            };
            self.d(m, at + Vec3::Y * (y + 0.12 * (t * 0.9 + fi).sin()), s, yaw, 0.0, (k - 0.5) * 0.3, &Look::flat(c));
            if i % 2 == 1 {
                self.d(Mesh::Torus, at + Vec3::Y * (y + step * 0.5), Vec3::new(ww * 1.5, ww * 1.5, 0.18), yaw, FRAC_PI_2, 0.0, &Look::glow(acc, 0.7));
            }
        }
    }

    /// Several gems leaning out of one point, like a crystal geode.
    pub fn cluster(&self, at: Vec3, s: f32, n: usize, seed: f32, t: f32, col: [f32; 3], e: f32) {
        for i in 0..n {
            let fi = i as f32;
            let a = fi / n as f32 * TAU + rnd(seed, fi) * 0.8;
            let lean = 0.35 + rnd(seed, fi + 9.0) * 0.5;
            let len = s * (0.8 + rnd(seed, fi + 3.0) * 0.9);
            let off = Vec3::new(a.cos() * lean, 1.0, a.sin() * lean).normalize() * len * 0.45;
            let m = if i % 2 == 0 { Mesh::Octahedron } else { Mesh::Gem };
            self.d(m, at + off, Vec3::new(s * 0.32, len, s * 0.32), -a, lean * a.sin(), -lean * a.cos(), &Look::glow(lerp3(col, [1.0, 1.0, 1.0], 0.15 * (i % 3) as f32), e));
        }
        self.d(Mesh::Spiky, at + Vec3::Y * s * 0.25, Vec3::splat(s * 0.5), t * 0.6, 0.0, 0.0, &Look::glow(lerp3(col, [1.0, 1.0, 1.0], 0.5), e * 1.4));
    }

    /// Slabs winding up around an axis, each floating apart from the next.
    pub fn spiral_stair(&self, at: Vec3, r: f32, h: f32, n: usize, t: f32, col: [f32; 3], acc: [f32; 3]) {
        for i in 0..n {
            let fi = i as f32;
            let a = fi * 0.6 + t * 0.1;
            let p = at + Vec3::new(a.cos() * r, h * fi / n as f32 + 0.05 * (t + fi).sin(), a.sin() * r);
            self.d(Mesh::Cube, p, Vec3::new(r * 0.9, 0.14, 0.5), -a, 0.0, 0.0, &Look::flat(lerp3(col, acc, fi / n as f32 * 0.4)));
        }
        self.d(Mesh::Helix, at + Vec3::Y * h * 0.5, Vec3::new(r * 0.7, h, r * 0.7), t * 0.3, 0.0, 0.0, &Look::glow(acc, 0.8));
    }

    /// A column in pieces, the pieces hanging in the air with gaps between.
    pub fn broken_column(&self, at: Vec3, h: f32, r: f32, t: f32, seed: f32, col: [f32; 3], acc: [f32; 3]) {
        let n = 4;
        let seg = h / n as f32;
        for i in 0..n {
            let fi = i as f32;
            let k = rnd(seed, fi);
            let y = seg * (fi + 0.5) + fi * 0.18 + 0.1 * (t * 0.7 + fi * 1.7).sin() * fi;
            let off = Vec3::new((k - 0.5) * 0.15 * fi, 0.0, (rnd(seed, fi + 5.0) - 0.5) * 0.15 * fi);
            self.d(Mesh::Cylinder, at + off + Vec3::Y * y, Vec3::new(r * 2.0, seg * 0.82, r * 2.0), k * 6.0 + t * 0.05 * fi, (k - 0.5) * 0.12 * fi, 0.0, &Look::flat(col));
        }
        self.d(Mesh::Torus, at + Vec3::Y * h * 0.62, Vec3::new(r * 4.0, r * 4.0, 0.12), t * 0.4, FRAC_PI_2 + 0.25 * (t * 0.5).sin(), 0.0, &Look::glow(acc, 0.9));
        self.d(Mesh::Gem, at + Vec3::Y * (h + 0.9 + 0.15 * (t * 1.3).sin()), Vec3::splat(r * 1.1), t * 0.8, 0.0, 0.0, &Look::glow(acc, 1.2));
    }

    /// A wire cube with a smaller turning shape inside.
    pub fn cage(&self, at: Vec3, s: f32, t: f32, frame: &Look, inner: Mesh, inner_look: &Look) {
        self.d(Mesh::Frame, at, Vec3::splat(s), t * 0.3, 0.0, 0.0, frame);
        self.d(inner, at, Vec3::splat(s * 0.55), -t * 0.9, t * 0.5, 0.0, inner_look);
    }

    /// Flower-like bloom: petals of stretched spheres round a spiked heart.
    pub fn bloom(&self, at: Vec3, s: f32, n: usize, t: f32, petal: [f32; 3], heart: [f32; 3]) {
        for i in 0..n {
            let a = i as f32 / n as f32 * TAU + t * 0.2;
            let open = 0.9 + 0.2 * (t * 1.5 + i as f32).sin();
            let o = Vec3::new(a.cos(), 0.35, a.sin()) * s * 0.55;
            self.d(Mesh::Sphere, at + o, Vec3::new(s * 0.22, s * 0.08, s * 0.5 * open), -a + FRAC_PI_2, -0.5, 0.0, &Look::glow(petal, 0.5));
        }
        self.d(Mesh::Spiky, at + Vec3::Y * s * 0.25, Vec3::splat(s * 0.45), t, 0.0, 0.0, &Look::glow(heart, 1.4));
    }
}

impl<'a> Kit<'a> {
    /// A limb from `a` to `b`: a stretched shape (cylinder, cone...) whose y axis runs a to b.
    pub fn limb(&self, m: Mesh, a: Vec3, b: Vec3, r: f32, look: &Look) {
        let d = b - a;
        let len = d.length();
        if len < 1e-4 {
            return;
        }
        let q = dust_engine::glam::Quat::from_rotation_arc(Vec3::Y, d / len);
        let mat = dust_engine::glam::Mat4::from_scale_rotation_translation(Vec3::new(r * 2.0, len, r * 2.0), q, (a + b) * 0.5);
        self.g.draw(self.gl, m, &mat, look);
    }
}
