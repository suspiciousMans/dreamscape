//! Controller prompts. When the player's last input was a pad, on-screen key hints are
//! rewritten to the buttons that do the same thing, so every screen reads right without
//! each call site knowing about pads.

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};

static PAD: AtomicBool = AtomicBool::new(false);

pub fn set(on: bool) {
    PAD.store(on, Ordering::Relaxed);
}

pub fn on() -> bool {
    PAD.load(Ordering::Relaxed)
}

/// Longest phrases first, so a combined hint is rewritten as a whole.
const SWAPS: &[(&str, &str)] = &[
    ("[WASD / left stick]", "[left stick]"),
    ("[arrows / right stick]", "[right stick]"),
    ("Move the mouse.", "Move the right stick."),
    ("[SPACE / A]", "[A]"),
    ("HOLD [L]", "HOLD [D-PAD DOWN]"),
    ("[F] strikes", "[B] strikes"),
    ("[SHIFT / E]", "[X / Y]"),
    ("[ESC / P] pause", "[START] pause"),
    ("Press G.", "Press D-PAD LEFT."),
    ("Press Q to", "Press R3 to"),
    ("ENTER or click", "A"),
    ("type the letters and digits   BACKSPACE erase   ENTER dream it", "type the letters and digits   BACKSPACE erase   ENTER dream it"),
    ("A/D or drag: turn   W/S: tilt   wheel or Q/E: zoom   F or 1-5: look   ENTER: take the picture   P: back to the dream", "left stick: turn and tilt   LB / RB: zoom   RB: look   A: take the picture   B: back to the dream"),
    ("arrows move   ENTER take or leave   ESC done", "D-PAD move   A take or leave   B done"),
    ("up/down choose   ENTER buy", "D-PAD choose   A buy"),
    ("LEFT / RIGHT choose    ENTER tear it open", "D-PAD choose    A tear it open"),
    ("ENTER carry   ·   X scrap", "A carry   ·   X scrap"),
    ("ENTER put down", "A put down"),
    ("ENTER: close the journal", "A: close the journal"),
    ("ENTER: finish the page", "A: finish the page"),
    ("ENTER: back to the menu", "A: back to the menu"),
    ("ENTER: skip", "A: skip"),
    ("ENTER to skip", "A to skip"),
    ("ENTER wake up", "A wake up"),
];

/// `s` as the player should read it right now.
pub fn tr(s: &str) -> Cow<'_, str> {
    if !on() || !s.bytes().any(|b| b.is_ascii_uppercase() || b == b'[' || b == b'/') {
        return Cow::Borrowed(s);
    }
    let mut out: Option<String> = None;
    for (k, v) in SWAPS {
        if k == v {
            continue;
        }
        let cur = out.as_deref().unwrap_or(s);
        if cur.contains(k) {
            out = Some(cur.replace(k, v));
        }
    }
    match out {
        Some(o) => Cow::Owned(o),
        None => Cow::Borrowed(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn swaps_only_with_a_pad() {
        set(false);
        assert_eq!(tr("Good. Now jump. [SPACE / A]"), "Good. Now jump. [SPACE / A]");
        set(true);
        assert_eq!(tr("Good. Now jump. [SPACE / A]"), "Good. Now jump. [A]");
        assert_eq!(tr("ENTER: skip"), "A: skip");
        assert_eq!(tr("You can wear what you have found. Press G."), "You can wear what you have found. Press D-PAD LEFT.");
        set(false);
    }
}
