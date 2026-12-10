//! The eye of the first Dreamscape, cell for cell: the same socket, lids,
//! lashes, iris, slit (round once lucid), glint, gaze and blink, ported from
//! `games/dreamscape/src/pixels.rs`. Cells are (x, y), y grows downward,
//! (0, 0) is the eye's centre. Pure, so it is tested.

pub const EYE_HALF_W: i32 = 12;
pub const EYE_MAX_HALF_H: f32 = 6.0;
pub const IRIS_R: f32 = 4.6;
/// How far (in cells) the pupil may travel toward a shard, before clamping.
const GAZE_REACH: [f32; 2] = [7.0, 3.0];
pub const BLINK_PERIOD: f32 = 4.7;
pub const BLINK_LEN: f32 = 0.16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EyePx {
    Lid,
    Sclera,
    Iris,
    IrisRim,
    Pupil,
    Glint,
    Lash,
}

/// Socket half-heights (above, below) at column `x`, in cells.
pub fn socket(x: i32, openness: f32) -> (f32, f32) {
    let u = x as f32 / (EYE_HALF_W as f32 + 0.5);
    let h = EYE_MAX_HALF_H * openness.clamp(0.0, 1.0) * (1.0 - u * u).max(0.0);
    (h, h * 0.8)
}

/// The mask. Nothing but lashes is ever drawn outside it.
pub fn in_socket(x: i32, y: i32, openness: f32) -> bool {
    if x.abs() > EYE_HALF_W {
        return false;
    }
    let (above, below) = socket(x, openness);
    let y = y as f32;
    y >= -above - 0.5 && y <= below + 0.5
}

/// Inside the socket and not on its outline (the lid line).
fn interior(x: i32, y: i32, openness: f32) -> bool {
    in_socket(x, y, openness)
        && [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .all(|(dx, dy)| in_socket(x + dx, y + dy, openness))
}

/// Awake-but-dreaming: a 3-tall cat slit. Lucid: a dilated round pupil.
pub fn pupil_offsets(lucid: bool) -> Vec<(i32, i32)> {
    if lucid {
        let mut v = Vec::new();
        for dy in -2..=2 {
            for dx in -2..=2 {
                if ((dx * dx + dy * dy) as f32).sqrt() <= 2.3 {
                    v.push((dx, dy));
                }
            }
        }
        v
    } else {
        vec![(0, -1), (0, 0), (0, 1)]
    }
}

fn pupil_fits(c: (i32, i32), openness: f32, lucid: bool) -> bool {
    pupil_offsets(lucid)
        .iter()
        .all(|&(dx, dy)| interior(c.0 + dx, c.1 + dy, openness))
}

/// Where the pupil sits: as far toward the shard as possible while the whole
/// pupil stays inside the socket (shrinks the reach until it fits).
pub fn gaze_centre(dir: Option<[f32; 2]>, openness: f32, lucid: bool) -> (i32, i32) {
    let Some(d) = dir else { return (0, 0) };
    for k in (0..=10).rev() {
        let t = k as f32 / 10.0;
        let c = (
            (d[0] * GAZE_REACH[0] * t).round() as i32,
            (d[1] * GAZE_REACH[1] * t).round() as i32,
        );
        if pupil_fits(c, openness, lucid) {
            return c;
        }
    }
    (0, 0)
}

pub fn eye_pixels(openness: f32, gaze: Option<[f32; 2]>, lucid: bool) -> Vec<(i32, i32, EyePx)> {
    let (cx, cy) = gaze_centre(gaze, openness, lucid);
    let pupil: Vec<(i32, i32)> = pupil_offsets(lucid)
        .into_iter()
        .map(|(dx, dy)| (cx + dx, cy + dy))
        .collect();
    let mut out = Vec::new();
    let max_h = EYE_MAX_HALF_H as i32 + 1;
    for y in -max_h..=max_h {
        for x in -EYE_HALF_W..=EYE_HALF_W {
            if !in_socket(x, y, openness) {
                continue;
            }
            let d = (((x - cx).pow(2) + (y - cy).pow(2)) as f32).sqrt();
            let kind = if !interior(x, y, openness) {
                EyePx::Lid
            } else if (x, y) == (cx - 2, cy - 2) && d <= IRIS_R {
                EyePx::Glint
            } else if pupil.contains(&(x, y)) {
                EyePx::Pupil
            } else if d <= IRIS_R - 1.0 {
                EyePx::Iris
            } else if d <= IRIS_R {
                EyePx::IrisRim
            } else {
                EyePx::Sclera
            };
            out.push((x, y, kind));
        }
    }
    if openness > 0.3 {
        for x in [-6, -2, 2, 6] {
            let (above, _) = socket(x, openness);
            out.push((x, -((above + 0.5).floor() as i32) - 1, EyePx::Lash));
        }
    }
    out
}

/// 1.0 = open; dips to 0 for a quick blink every `BLINK_PERIOD` seconds.
pub fn blink(time: f32) -> f32 {
    let ph = time.rem_euclid(BLINK_PERIOD);
    if ph < BLINK_LEN {
        (2.0 * ph / BLINK_LEN - 1.0).abs()
    } else {
        1.0
    }
}

/// The first game's rainbow (0..1 round the wheel), for the iris and its rays.
pub fn hue(t: f32) -> [u8; 3] {
    let h = t.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    [(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eye_keeps_its_shape() {
        let open = eye_pixels(1.0, None, false);
        assert_eq!(open.iter().filter(|c| c.2 == EyePx::Pupil).count(), 3, "a three-tall slit");
        assert_eq!(open.iter().filter(|c| c.2 == EyePx::Lash).count(), 4);
        assert_eq!(open.iter().filter(|c| c.2 == EyePx::Glint).count(), 1);
        assert!(open.iter().all(|c| c.0.abs() <= EYE_HALF_W));
        let lucid = eye_pixels(1.0, None, true);
        assert!(lucid.iter().filter(|c| c.2 == EyePx::Pupil).count() > 9, "lucid: a round pupil");
        // Looking right moves the pupil right, and it never leaves the socket.
        let right = gaze_centre(Some([1.0, 0.0]), 1.0, false);
        assert!(right.0 > 0);
        let shut = eye_pixels(0.0, Some([1.0, 0.0]), false);
        assert!(shut.iter().all(|c| matches!(c.2, EyePx::Lid)), "shut: only the lid line");
        assert_eq!(blink(0.0), 1.0);
        assert!(blink(BLINK_LEN * 0.5) < 0.1);
    }
}
