"""Cut James's real hands out of his phone video and photos, for the first-person hands.

    python3 -I tools/handcut/cut.py VIDEO PHOTO_DIR    # writes dreamscape2/assets/hands/real/*.png

1. The video is split at 12 fps (the game's stop-motion rate); u2net (rembg) masks the
   person in every frame and in every photo.
2. The mask is cleaned: only skin-coloured pixels are kept (that drops the backpack, the
   strap and the shoes the mask also catches), then the biggest pieces, holes filled, the
   edge pulled in a pixel and softened, and the grey floor's spill taken off the rim.
3. Each clip is cropped by one fixed window (so the motion stays as filmed), anchored at
   the frame's bottom-right corner where the arm leaves the picture, scaled so the hands
   in every clip come out the same size, and saved as a 320x448 picture.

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

# name: (source, frames, k, (ox, oy), mirror)
#   source "v" = video frames at 12 fps (1-based), "p" = photo ids
#   k = source pixels per canvas pixel (bigger = the hand smaller); None fits the whole hand
#   ox, oy = where the crop's bottom-right corner sits, from the source's bottom-right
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
    lab = (lab - mu) / sd * REF[1] + REF[0]
    return cv2.cvtColor(np.clip(lab, 0, 255).astype(np.uint8), cv2.COLOR_LAB2RGB)


def fit(src, frames):
    """Source pixels per canvas pixel that fits every frame's hand into the canvas, which is
    anchored at the picture's bottom-right corner."""
    k = 1.9
    for n in frames:
        im = cutout(src, n)
        h, w = im.shape[:2]
        ys, xs = np.nonzero(im[..., 3] > 40)
        if len(xs):
            k = max(k, (w - xs.min()) / CW * 1.04, (h - ys.min()) / CH * 1.04)
    return k


def frame(src, n, k, off, mirror):
    im = cutout(src, n)
    h, w = im.shape[:2]
    x1, y1 = w + off[0], h + off[1]
    x0, y0 = x1 - CW * k, y1 - CH * k
    pil = Image.fromarray(im, "RGBA")
    pad = (int(CW * k) + 2, int(CH * k) + 2)
    big = Image.new("RGBA", (w + 2 * pad[0], h + 2 * pad[1]), (0, 0, 0, 0))
    big.paste(pil, pad)
    box = (int(x0 + pad[0]), int(y0 + pad[1]), int(x1 + pad[0]), int(y1 + pad[1]))
    out = big.crop(box).resize((CW, CH), Image.LANCZOS)
    if mirror:
        out = ImageOps.mirror(out)
    # Soften the straight cut where the arm leaves the picture (right and bottom edges).
    a = np.array(out.split()[3]).astype(np.float32)
    ramp = np.clip(np.arange(12, dtype=np.float32) / 12.0, 0, 1)
    a[:, CW - 12 :] *= ramp[::-1][None, :]
    a[CH - 6 :, :] *= np.linspace(1.0, 0.4, 6, dtype=np.float32)[:, None]
    out.putalpha(Image.fromarray(a.astype(np.uint8)))
    return out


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
    if len(gaps) < 2:
        return pic
    gaps = sorted(gaps)
    i = min(which, len(gaps) - 2)
    x0, x1 = gaps[i], gaps[i + 1]
    # Both halves meet at a finger gap, so the join only shows across the palm: cross-fade it.
    ov = 16
    left = a[:, : x1 + ov // 2].astype(np.float32)
    right = a[:, x0 - ov // 2 :].astype(np.float32)
    w = left.shape[1] + right.shape[1] - ov
    wide = np.zeros((CH, w, 4), np.float32)
    wide[:, : left.shape[1]] = left
    t = np.linspace(0, 1, ov, dtype=np.float32)[None, :, None]
    o0 = left.shape[1] - ov
    wide[:, o0 : o0 + ov] = left[:, -ov:] * (1 - t) + right[:, :ov] * t
    wide[:, o0 + ov :] = right[:, ov:]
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
    for name, (src, frames, k, off, mirror) in CLIPS.items():
        k = k or fit(src, frames)
        print(name, "k =", round(k, 2))
        for i, n in enumerate(frames):
            path = os.path.join(OUT, f"{name}_{i}.png")
            frame(src, n, k, off, mirror).save(path)
            # 256 colours with soft alpha: small enough to ship, no visible banding.
            os.system(f'pngquant --force --quality 75-98 --speed 1 --ext .png "{path}"')
    # The dream hand (six fingers) and the true one (five), for looking at your hands.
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
# Fingers spread (the open hand, held up close).
clip("open", "v", [207, 209, 211, 213], None)
# Spread -> claw -> fist, as filmed.
clip("clench", "v", range(111, 130), None)
# Every finger going.
clip("wiggle", "v", range(131, 167), None)
# Rock on: from the wiggle, the moment the middle fingers fold and the horns go up.
clip("horns", "v", [140, 142, 143, 144, 145], None)
# Fingers folding down until only the index is left.
clip("point", "v", range(219, 240, 2), None)
# The back of a fist.
clip("fist", "v", [245, 247, 249], None)
# Finger gun, then the bird (both from the video).
clip("gun", "v", [178, 179, 180], None)
clip("bird", "v", [181, 182, 183, 184], None)
# Photos: back of the hand, palm, pointing, thumbs up.
clip("pback", "p", ["3231", "3235"], None)
clip("palm", "p", ["3232", "3236"], None)
clip("ppoint", "p", ["3233"], None)
clip("thumb", "p", ["3234", "3237", "3238"], None)

if __name__ == "__main__":
    main()
