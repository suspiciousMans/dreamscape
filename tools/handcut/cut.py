"""Cut James's real hands out of his phone video and photos, for the first-person hands.

    python3 -I tools/handcut/cut.py VIDEO PHOTO_DIR    # writes dreamscape2/assets/hands/real/*.png

1. The video is split at 12 fps (the game's stop-motion rate); u2net (rembg) masks the
   person in every frame and in every photo.
2. The mask is cleaned: only skin-coloured pixels are kept (that drops the backpack, the
   strap and the shoes the mask also catches), then the biggest pieces, holes filled, the
   edge pulled in a pixel and softened, and the grey floor's spill taken off the rim.
3. Four photos are of the left hand (the phone was in the right): they are mirrored, so
   every picture is a right hand and the game mirrors it for the left.
4. Where the arm leaves the frame it is carried on (extruded along the arm), so no picture
   has an arm that just stops.
5. Each clip gets one fixed placement (so the motion stays as filmed): the palm (the
   widest round part of the mask) is scaled to the same size and put in the same spot in
   every clip, and the picture saved at 320x448.

The clip list (`CLIPS`) names the source frames and how each one is framed.
"""

import os
import sys

import cv2
import numpy as np
from PIL import Image, ImageOps

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, "dreamscape2", "assets", "hands", "real")
TMP = "/tmp/handcut"
CW, CH = 320, 448  # canvas size of one picture

# name: (source, frames, size, (ox, oy), mirror)
#   source "v" = video frames at 12 fps (1-based), "p" = photo ids
#   size = how much bigger than the others this clip's hand should come out (None = 1);
#   used where the widest part is not the palm (a fist seen side on)
CLIPS = {}


def clip(name, src, frames, k=None, off=(0, 0), mirror=False):
    CLIPS[name] = (src, list(frames), k, off, mirror)


def split(video):
    os.makedirs(f"{TMP}/v", exist_ok=True)
    if not os.listdir(f"{TMP}/v"):
        os.system(f'ffmpeg -v error -y -i "{video}" -vf "fps=12,scale=720:-2" -q:v 2 {TMP}/v/%04d.jpg')


def masks(photo_dir):
    from rembg import new_session, remove

    s = new_session("u2net")
    os.makedirs(f"{TMP}/p", exist_ok=True)
    for f in sorted(os.listdir(photo_dir)):
        if not f.lower().endswith((".jpg", ".jpeg")):
            continue
        n = f.split("IMG_")[-1][:4]
        if os.path.exists(f"{TMP}/p/{n}.jpg"):
            continue
        im = ImageOps.exif_transpose(Image.open(os.path.join(photo_dir, f))).convert("RGB")
        im = im.resize((720, round(720 * im.height / im.width)), Image.LANCZOS)
        im.save(f"{TMP}/p/{n}.jpg", quality=95)
    for d in ("v", "p"):
        for f in sorted(os.listdir(f"{TMP}/{d}")):
            if not f.endswith(".jpg"):
                continue
            mp = f"{TMP}/{d}/{f[:-4]}_m.png"
            if not os.path.exists(mp):
                remove(Image.open(f"{TMP}/{d}/{f}"), session=s, only_mask=True).save(mp)


def cutout(src, n):
    """The hand alone, RGBA at source size."""
    base = f"{TMP}/{src}/{n:04d}" if src == "v" else f"{TMP}/{src}/{n}"
    rgb = np.array(Image.open(base + ".jpg").convert("RGB"))
    m = np.array(Image.open(base + "_m.png").convert("L")).astype(np.float32) / 255.0
    ycc = cv2.cvtColor(rgb, cv2.COLOR_RGB2YCrCb).astype(np.float32)
    y, cr, cb = ycc[..., 0], ycc[..., 1], ycc[..., 2]
    # Not skin: the black bag and strap, the shoes (dark) and the grey floor (no colour).
    chroma = np.hypot(cr - 128.0, cb - 128.0)
    skin = ((y > 85) & (chroma > 7) & (cr > cb)).astype(np.uint8)
    skin = cv2.morphologyEx(skin, cv2.MORPH_CLOSE, np.ones((7, 7), np.uint8))
    a = ((m > 0.5) & (skin > 0)).astype(np.uint8)
    # Keep the big pieces only, with their holes filled.
    num, lab, stats, _ = cv2.connectedComponentsWithStats(a, 8)
    if num > 1:
        big = stats[1:, cv2.CC_STAT_AREA].max()
        keep = [i for i in range(1, num) if stats[i, cv2.CC_STAT_AREA] > big * 0.25]
        a = np.isin(lab, keep).astype(np.uint8)
    cnts, _ = cv2.findContours(a, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_NONE)
    a = np.zeros_like(a)
    cv2.drawContours(a, cnts, -1, 1, -1)
    a = cv2.erode(a, np.ones((3, 3), np.uint8))
    alpha = cv2.GaussianBlur(a.astype(np.float32), (5, 5), 1.0)
    # Take the floor's grey off the rim: pull edge pixels towards the skin colour inside.
    inner = cv2.erode(a, np.ones((9, 9), np.uint8))
    if inner.any():
        mean = rgb[inner > 0].mean(axis=0)
        rim = ((alpha > 0) & (inner == 0))[..., None]
        rgb = np.where(rim, (rgb * 0.6 + mean * 0.4), rgb).astype(np.uint8)
    if src == "v":
        rgb = match_skin(rgb, alpha > 0.5)
    return np.dstack([rgb, (alpha * 255).astype(np.uint8)])


REF = None


def match_skin(rgb, inside):
    """The phone video is paler and yellower than the photos: move its skin to the photos'
    tone (mean and spread in Lab), so a clip and a photo look like the same hand."""
    global REF
    if REF is None:
        im = cutout("p", "3231")
        lab = cv2.cvtColor(im[..., :3], cv2.COLOR_RGB2LAB).astype(np.float32)
        px = lab[im[..., 3] > 128]
        REF = (px.mean(0), px.std(0))
    lab = cv2.cvtColor(rgb, cv2.COLOR_RGB2LAB).astype(np.float32)
    px = lab[inside]
    if len(px) < 100:
        return rgb
    mu, sd = px.mean(0), px.std(0) + 1e-3
    # Lightness: mean and spread. Colour: the mean only (scaling it brings out green).
    lab[..., 0] = (lab[..., 0] - mu[0]) / sd[0] * REF[1][0] + REF[0][0]
    lab[..., 1:] = lab[..., 1:] - mu[1:] + REF[0][1:]
    return cv2.cvtColor(np.clip(lab, 0, 255).astype(np.uint8), cv2.COLOR_LAB2RGB)


# Left-hand photos (mirrored into right hands).
LEFT = {"3231", "3232", "3233", "3234"}
PALM_R = 56.0  # palm radius in the canvas, pixels
PALM_AT = (160.0, 255.0)  # palm centre in the canvas
PAD = 700  # room around a source frame for the carried-on arm


def hand_of(src, n, mirror=False):
    im = cutout(src, n)
    if (src == "p" and n in LEFT) or mirror:
        im = im[:, ::-1].copy()
    return im


def exit_point(a):
    """Where the arm leaves the frame (the middle of the hand on the bottom and right edges)."""
    h, w = a.shape
    pts = [np.c_[np.nonzero(a[-1])[0], np.full(a[-1].sum(), h - 1)], np.c_[np.full(a[:, -1].sum(), w - 1), np.nonzero(a[:, -1])[0]]]
    pts = [p for p in pts if len(p)]
    if not pts:
        ys, xs = np.nonzero(a)
        return np.array([xs.mean(), h - 1], np.float32)
    return np.concatenate(pts).mean(axis=0).astype(np.float32)


def palm(im):
    """The palm: the widest round part of the hand, away from where the arm leaves the frame
    (close to the camera the forearm is wider than the palm, so plain width is not enough)."""
    a = (im[..., 3] > 128).astype(np.uint8)
    d = cv2.distanceTransform(a, cv2.DIST_L2, 5)
    e = exit_point(a > 0)
    yy, xx = np.mgrid[0 : a.shape[0], 0 : a.shape[1]].astype(np.float32)
    far = np.hypot(xx - e[0], yy - e[1]) * a
    k = far / (far.max() + 1e-6)
    score = d * k * k
    y, x = np.unravel_index(score.argmax(), score.shape)
    return np.array([x, y], np.float32), float(d[y, x])


def arm_dir(im, c):
    """Which way the arm leaves the frame: from the palm to where it crosses the edge."""
    d = exit_point(im[..., 3] > 128) - c
    return d / (np.linalg.norm(d) + 1e-6), None


def cut_edges(im, c, d):
    """How much of the hand (not the arm) touches the frame edge: fingers cut off by the camera."""
    a = im[..., 3] > 128
    h, w = a.shape
    pts = np.concatenate([np.c_[np.nonzero(a[0])[0], np.zeros(a[0].sum())], np.c_[np.zeros(a[:, 0].sum()), np.nonzero(a[:, 0])[0]],
                          np.c_[np.full(a[:, -1].sum(), w - 1), np.nonzero(a[:, -1])[0]], np.c_[np.nonzero(a[-1])[0], np.full(a[-1].sum(), h - 1)]])
    if not len(pts):
        return 0
    return int(((pts - c) @ d < 0).sum())


def extrude(im, d):
    """The frame padded all round, the arm carried on past the edge in direction `d`."""
    h, w = im.shape[:2]
    H, W = h + 2 * PAD, w + 2 * PAD
    yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
    qx, qy = xx - PAD, yy - PAD
    dx, dy = float(d[0]), float(d[1])
    big = np.inf

    def enter(q, dc, hi):
        # Smallest t >= 0 with q - t*dc inside [0, hi], per axis (inf if it never is).
        t = np.zeros_like(q)
        if abs(dc) < 1e-4:
            t[(q < 0) | (q > hi)] = big
            return t
        t = np.where(q > hi, (q - hi) / dc, t)
        t = np.where(q < 0, q / dc, t)
        t[t < 0] = big
        return t

    t = np.maximum(enter(qx, dx, w - 1.0), enter(qy, dy, h - 1.0)) + 3.0
    t = np.where(np.isfinite(t), t, 0.0)
    px, py = qx - t * dx, qy - t * dy
    never = t == 0.0
    inside = (qx >= 0) & (qx <= w - 1) & (qy >= 0) & (qy <= h - 1)
    ok = ~never & (px >= 0) & (px <= w - 1) & (py >= 0) & (py <= h - 1)
    mx = np.where(inside, qx, np.where(ok, px, -10)).astype(np.float32)
    my = np.where(inside, qy, np.where(ok, py, -10)).astype(np.float32)
    out = cv2.remap(im, mx, my, cv2.INTER_LINEAR, borderMode=cv2.BORDER_CONSTANT, borderValue=(0, 0, 0, 0))
    # The carried-on arm copies one row of skin along its length, which streaks: soften it
    # across, and shade it a little as it goes away.
    soft = cv2.GaussianBlur(out, (0, 0), 6)
    ext = (~inside & ok)[..., None]
    shade = np.clip(1.0 - np.where(ok, t, 0) / 900.0, 0.82, 1.0)[..., None]
    soft = soft.astype(np.float32)
    soft[..., :3] *= shade
    soft[..., 3:] = out[..., 3:]
    return np.where(ext, soft, out).clip(0, 255).astype(np.uint8)


# Clips whose turn is set by hand (the close-up point would lean over too far).
TURN = {}
ARM_TO = np.array([0.3, 1.0], np.float32) / np.hypot(0.3, 1.0)  # the arm runs down and a little right


def place_clip(src, frames, size, mirror=False):
    """One placement for the clip: its palms' mean centre and radius -> PALM_AT, PALM_R, and a
    turn that points its arm down off the bottom of the picture (so an arm never ends at the
    picture's side, which would show when the hand moves in)."""
    cs, rs, ds = [], [], []
    for n in frames:
        im = hand_of(src, n, mirror)
        c, r = palm(im)
        cs.append(c)
        rs.append(r)
        ds.append(arm_dir(im, c)[0])
    d = np.mean(ds, axis=0)
    turn = np.arctan2(ARM_TO[1], ARM_TO[0]) - np.arctan2(d[1], d[0])
    turn = float(np.clip((turn + np.pi) % (2 * np.pi) - np.pi, -0.7, 0.7))
    return np.mean(cs, axis=0), float(np.median(rs)) / size, turn


def frame(src, n, c, r, turn, mirror=False):
    im = hand_of(src, n, mirror)
    pc, _ = palm(im)
    d, _ = arm_dir(im, pc)
    bad = cut_edges(im, pc, d)
    big = extrude(im, d)
    s = PALM_R / r
    co, si = np.cos(turn) * s, np.sin(turn) * s
    cx, cy = c[0] + PAD, c[1] + PAD
    m = np.float32([[co, -si, PALM_AT[0] - co * cx + si * cy], [si, co, PALM_AT[1] - si * cx - co * cy]])
    out = cv2.warpAffine(big, m, (CW, CH), flags=cv2.INTER_AREA if s < 1 else cv2.INTER_LINEAR, borderMode=cv2.BORDER_CONSTANT, borderValue=(0, 0, 0, 0))
    a = out[..., 3].astype(np.float32)
    # Soften where the arm meets the picture's edges.
    ramp = np.linspace(0.0, 1.0, 14, dtype=np.float32)
    a[:, -14:] *= ramp[::-1][None, :]
    a[-14:, :] *= ramp[::-1][:, None]
    a[:, :14] *= ramp[None, :]
    out[..., 3] = a.astype(np.uint8)
    return Image.fromarray(out, "RGBA"), bad


def wriggle(pic, phase):
    """The fingers will not keep still: bend the top of the picture side to side, more
    towards the fingertips, each finger out of step with the next."""
    a = np.array(pic)
    ys = np.nonzero((a[..., 3] > 100).any(axis=1))[0]
    top, knuckle = ys.min(), ys.min() + (CH - ys.min()) * 0.45
    yy, xx = np.mgrid[0:CH, 0:CW].astype(np.float32)
    k = np.clip((knuckle - yy) / (knuckle - top), 0, 1) ** 1.5
    dx = 7.0 * k * np.sin(phase * 2 * np.pi + xx / 18.0)
    return Image.fromarray(cv2.remap(a, (xx + dx).astype(np.float32), yy.astype(np.float32), cv2.INTER_LINEAR, borderMode=cv2.BORDER_CONSTANT), "RGBA")


def six_fingers(pic, which):
    """The dream hand: the palm photo with one finger (and its strip of palm) doubled.
    `which` counts the gaps between fingers from the thumb side; the finger after it is copied."""
    a = np.array(pic)
    al = a[..., 3] > 100
    ys = np.nonzero(al.any(axis=1))[0]
    top = ys.min()
    # Across the fingers, the first row down from the tips that crosses four of them.
    gaps = []
    for y in range(top, CH):
        xs = np.nonzero(al[y])[0]
        runs = np.split(xs, np.nonzero(np.diff(xs) > 1)[0] + 1) if len(xs) else []
        if len(runs) >= 4:
            gaps = [int((r0[-1] + r1[0]) / 2) for r0, r1 in zip(runs, runs[1:])]
            break
    # Where the fingers join the palm: the first row below that is one piece.
    knuckle = CH
    for y2 in range(y if gaps else CH, CH):
        xs = np.nonzero(al[y2])[0]
        if len(xs) and len(np.split(xs, np.nonzero(np.diff(xs) > 1)[0] + 1)) <= 2:
            knuckle = y2
            break
    if len(gaps) < 2:
        return pic
    gaps = sorted(gaps)
    # The finger nearest the middle of the hand (its strip of palm is all palm, no edge).
    xs = np.nonzero(al.any(axis=0))[0]
    mid = (xs.min() + xs.max()) / 2
    i = min(range(len(gaps) - 1), key=lambda j: abs((gaps[j] + gaps[j + 1]) / 2 - mid))
    x0, x1 = gaps[i], gaps[i + 1]
    # Both halves meet at a finger gap, so the join only shows across the palm: cross-fade it.
    ov = 40
    left = a[:, : x1 + ov // 2].astype(np.float32)
    right = a[:, x0 - ov // 2 :].astype(np.float32)
    w = left.shape[1] + right.shape[1] - ov
    wide = np.zeros((CH, w, 4), np.float32)
    wide[:, : left.shape[1]] = left
    # A sharp join between the fingers (a soft one would leave a ghost finger), a soft one
    # across the palm and wrist.
    j = np.arange(ov, dtype=np.float32)[None, :]
    width = np.where(np.arange(CH)[:, None] < knuckle - 6, 3.0, ov)
    t = np.clip((j - ov / 2) / width + 0.5, 0, 1)[..., None]
    o0 = left.shape[1] - ov
    wide[:, o0 : o0 + ov] = left[:, -ov:] * (1 - t) + right[:, :ov] * t
    wide[:, o0 + ov :] = right[:, ov:]
    # Below the palm the strip would cut through the wrist's edge (a double edge): there,
    # stretch the original row to the new width instead, blending into it over the heel.
    widths = al.sum(axis=1)
    palm_w = widths[knuckle : knuckle + 60].max() if knuckle < CH else widths.max()
    wrist = next((y2 for y2 in range(knuckle + 20, CH) if widths[y2] < 0.75 * palm_w), CH)
    stretched = cv2.resize(a, (w, CH), interpolation=cv2.INTER_LINEAR).astype(np.float32)
    k = np.clip((np.arange(CH) - (wrist - 30)) / 30.0, 0, 1)[:, None, None]
    wide = wide * (1 - k) + stretched * k
    im = Image.fromarray(wide.clip(0, 255).astype(np.uint8), "RGBA")
    # Squeeze back to the canvas, keeping the wrist where it was (bottom middle).
    return im.resize((CW, CH), Image.LANCZOS)


def main():
    video, photos = sys.argv[1], sys.argv[2]
    split(video)
    masks(photos)
    os.makedirs(OUT, exist_ok=True)
    for f in os.listdir(OUT):
        os.remove(os.path.join(OUT, f))
    for name, (src, frames, size, off, mirror) in CLIPS.items():
        c, r, turn = place_clip(src, frames, size or 1.0, mirror)
        turn = TURN.get(name, turn)
        bads = []
        for i, n in enumerate(frames):
            path = os.path.join(OUT, f"{name}_{i}.png")
            pic, bad = frame(src, n, c, r, turn, mirror)
            bads.append(bad)
            pic.save(path)
            # 256 colours with soft alpha: small enough to ship, no visible banding.
            os.system(f'pngquant --force --quality 75-98 --speed 1 --ext .png "{path}"')
        print(name, "palm r", round(r, 1), "turn", round(turn, 2))
    six = six_fingers(Image.open(os.path.join(OUT, "palm_0.png")).convert("RGBA"), 0)
    for i in range(4):
        path = os.path.join(OUT, f"six_{i}.png")
        wriggle(six, i / 4.0).save(path)
        os.system(f'pngquant --force --quality 75-98 --speed 1 --ext .png "{path}"')
    # The table the game reads the pictures from.
    lines = ["//! Generated by tools/handcut/cut.py: James's real hands, cut out of his video and photos.", "", "/// Every picture, in clip order.", "pub const PICS: &[&[u8]] = &["]
    names = list(CLIPS) + ["six"]
    start = 0
    table = []
    for name in names:
        n = len(CLIPS[name][1]) if name in CLIPS else 4
        for i in range(n):
            lines.append(f'    include_bytes!("../assets/hands/real/{name}_{i}.png"),')
        table.append((name, start, n))
        start += n
    lines.append("];")
    lines.append("")
    lines.append("/// Each clip's name, its first picture in `PICS` and how many it has.")
    lines.append("pub const CLIPS: &[(&str, usize, usize)] = &[")
    for name, st, n in table:
        lines.append(f'    ("{name}", {st}, {n}),')
    lines.append("];")
    with open(os.path.join(ROOT, "dreamscape2", "src", "hand_pics.rs"), "w") as f:
        f.write("\n".join(lines) + "\n")
    print("wrote", sum(len(c[1]) for c in CLIPS.values()), "pictures")


# ----------------------------------------------------------------------------- clips

# The hands while you play: the back of your hand, relaxed (video), breathing a little.
clip("rest", "v", [37, 39, 41, 43, 45, 47], None)
# Spread -> claw -> fist, as filmed.
clip("clench", "v", [111, 115] + list(range(117, 128)), None)  # 112-114 and 116 are blurred into the bag
# Every finger going.
clip("wiggle", "v", range(131, 167), None)
# Rock on: from the wiggle, the moment the middle fingers fold and the horns go up.
clip("horns", "v", [140, 142, 143, 144, 145], None)
# Fingers folding down until only the index is left. From about 16 s in, the video is of
# the left hand (the phone changed hands): mirrored.
clip("point", "v", range(219, 240, 2), None, mirror=True)
# The back of a fist (the clench at its tightest).
clip("fist", "v", [121, 123, 125], None)
# Finger gun, then the bird (both from the video).
clip("gun", "v", [178], None)  # 179-180 are mid-flick blurs
clip("bird", "v", [181, 182, 183, 184], None)
# Photos: back of the hand, palm, pointing, thumbs up.
clip("pback", "p", ["3231", "3235"], None)
clip("palm", "p", ["3232", "3236"], None)
clip("ppoint", "p", ["3233"], None)
clip("thumb", "p", ["3234", "3237", "3238"], None)

if __name__ == "__main__":
    main()
