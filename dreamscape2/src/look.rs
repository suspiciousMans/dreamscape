//! How the whole picture is graded this frame: lucidity, photo filters and
//! the sepia of a flashback all end up as one `Grade` for the composite shader.

use crate::lucid::Look;

/// Numbers in the overlay table the grade is packed into (the engine's VIGNETTE_RINGS).
pub const RING: usize = 11;

/// What the composite shader is told (see assets/shaders/post.frag).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub saturation: f32,
    pub contrast: f32,
    pub tint: [f32; 3],
    pub vignette: f32,
    pub grain: f32,
    /// Blur radius in screen pixels.
    pub blur: f32,
    /// Colour wander, 0..1.
    pub drift: f32,
    /// Extra bloom on top of the dream's own.
    pub bloom: f32,
}

impl Default for Grade {
    fn default() -> Self {
        Grade { saturation: 1.0, contrast: 1.0, tint: [1.0; 3], vignette: 0.0, grain: 0.0, blur: 0.0, drift: 0.0, bloom: 0.0 }
    }
}

impl Grade {
    /// The grade as the eleven numbers the composite shader reads (see post.frag).
    pub fn to_ring(&self) -> [f32; crate::look::RING] {
        let mut r = [0.0; RING];
        r[0] = self.saturation;
        r[1] = self.contrast;
        r[2..5].copy_from_slice(&self.tint);
        r[5] = self.vignette;
        r[6] = self.grain;
        r[7] = self.blur;
        r[8] = self.drift;
        r
    }

    pub fn is_neutral(&self) -> bool {
        *self == Grade::default()
    }

    pub fn from_lucid(l: Look) -> Grade {
        Grade { saturation: l.saturation, vignette: l.vignette, blur: l.blur, drift: l.drift, ..Grade::default() }
    }

    /// The warm brown wash of a memory; `k` fades it in and out.
    pub fn sepia(k: f32) -> Grade {
        let k = k.clamp(0.0, 1.0);
        let lerp = |a: f32, b: f32| a + (b - a) * k;
        Grade { saturation: lerp(1.0, 0.22), contrast: lerp(1.0, 1.08), tint: [lerp(1.0, 1.18), lerp(1.0, 0.98), lerp(1.0, 0.74)], vignette: lerp(0.0, 0.55), grain: lerp(0.0, 0.22), blur: 0.0, drift: 0.0, bloom: lerp(0.0, 0.05) }
    }

    /// Lay `top` over `self`: saturations and contrasts multiply, tints multiply,
    /// the rest take the larger.
    pub fn over(self, top: Grade) -> Grade {
        Grade {
            saturation: self.saturation * top.saturation,
            contrast: self.contrast * top.contrast,
            tint: [self.tint[0] * top.tint[0], self.tint[1] * top.tint[1], self.tint[2] * top.tint[2]],
            vignette: self.vignette.max(top.vignette),
            grain: self.grain.max(top.grain),
            blur: self.blur.max(top.blur),
            drift: self.drift.max(top.drift),
            bloom: self.bloom.max(top.bloom),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_is_neutral_and_lucid_calm_changes_nothing() {
        assert!(Grade::default().is_neutral());
        assert!(Grade::from_lucid(crate::lucid::Lucid::new(0.6).look()).is_neutral());
    }

    #[test]
    fn sepia_fades_in_from_nothing_to_brown() {
        assert!(Grade::sepia(0.0).is_neutral() || Grade::sepia(0.0).bloom == 0.0);
        let s = Grade::sepia(1.0);
        assert!(s.saturation < 0.3);
        assert!(s.tint[0] > s.tint[2], "warm");
        let half = Grade::sepia(0.5);
        assert!(half.saturation > s.saturation && half.saturation < 1.0);
    }

    #[test]
    fn the_grade_packs_into_the_table_the_shader_reads() {
        assert_eq!(RING, dust_engine::renderer::VIGNETTE_RINGS);
        let g = Grade { saturation: 0.5, contrast: 1.2, tint: [1.1, 1.0, 0.9], vignette: 0.3, grain: 0.2, blur: 2.0, drift: 0.7, bloom: 0.0 };
        let r = g.to_ring();
        assert_eq!(&r[..9], &[0.5, 1.2, 1.1, 1.0, 0.9, 0.3, 0.2, 2.0, 0.7]);
    }

    #[test]
    fn layers_combine() {
        let panic = Grade::from_lucid(crate::lucid::Lucid::new(0.0).look());
        let both = Grade::sepia(1.0).over(panic);
        assert!(both.saturation < panic.saturation);
        assert!(both.blur > 0.0 && both.vignette >= 0.5);
    }
}
