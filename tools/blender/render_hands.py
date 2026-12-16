"""Render the first-person hands as pixel-art frames for the "look at your hands" moment.

    python3 tools/blender/render_hands.py            # writes dreamscape2/assets/hands/*.png

A right hand, palm towards your eyes, is grown from metaballs with jointed fingers, lit in
Cycles as matte plasticine (thumbprint dents, pressed lumps) at a small size, then turned into pixel art: a shared skin palette, a Bayer dither
and a one-pixel ink outline. The game mirrors it for the left hand (moments.rs).

Frames: six_0..3 are the dream hand (six fingers that will not keep still), five_0..1 the
hand once you look properly (five fingers, barely breathing).
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build_models as bm  # noqa: E402
import bpy  # noqa: E402
from mathutils import Vector  # noqa: E402
from PIL import Image  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, "dreamscape2", "assets", "hands")
W, H = 216, 252  # pixel size of one frame (wide enough for a spread thumb)


def finger(m, base, ang, lens, rs, curl, side_lean):
    """Three phalanges from `base`, fanned by `ang` (radians from straight up), each joint
    bent towards the palm by `curl` (radians)."""
    p = Vector(base)
    # The first joint (the knuckle) bends too, so a fist folds down rather than standing tall.
    a, bend = ang, curl[0] * 0.75
    for i, (l, r) in enumerate(zip(lens, rs)):
        d = Vector((math.sin(a) * math.cos(bend), math.cos(a) * math.cos(bend), math.sin(bend)))
        q = p + d * l
        m.cap(p, q, r)
        # Pads on the palm side of each segment, and a knuckle crease between them.
        mid = (p + q) * 0.5 + Vector((0, 0, r * 0.35))
        m.ball(mid, r * 0.82)
        p = q
        bend += curl[i]
        a += side_lean
    m.ball(p, rs[-1] * 0.95)
    return p


def build_hand(fingers, t, wriggle, curl=0.0, point=False, thumb_in=0.0, spread=1.0, curls=None, thumb_up=0.0, turn=0.0, fat=1.0):
    """A right hand: x to its thumb side, y up the fingers, palm towards +z.

    `curls` bends each finger on its own (little to index, overriding `curl`), `thumb_up`
    stands the thumb straight up out of a fist, `turn` rolls the whole hand about the arm
    (radians) and `fat` thickens the fingers: the hands are modelled on James's photos of
    his own hand, a broad palm with thick fingers."""
    m = bm.Meta(res=0.0018)
    m.ell((0.0, 0.05, 0.0), (0.044, 0.05, 0.015))  # palm
    m.ell((0.0, 0.004, -0.001), (0.033, 0.03, 0.016))  # heel
    m.ell((0.028, 0.03, 0.008), (0.017, 0.03, 0.013))  # thenar pad (thumb mound)
    m.ell((-0.03, 0.035, 0.006), (0.013, 0.034, 0.011))  # hypothenar pad
    m.ell((0.0, 0.086, 0.004), (0.04, 0.011, 0.008))  # pads under the knuckles
    n = fingers - 1
    xs = [-0.034 + 0.068 * i / (n - 1) for i in range(n)]
    # Little finger to index: proportions of a real hand, in metres.
    if n == 4:
        lens = [(0.028, 0.019, 0.017), (0.038, 0.025, 0.019), (0.043, 0.027, 0.02), (0.039, 0.024, 0.019)]
    else:
        lens = [(0.026 + 0.012 * math.sin(math.pi * i / (n - 1)), 0.02, 0.017) for i in range(n)]
    for i, x in enumerate(xs):
        s = i / (n - 1)
        r0 = 0.0113 if n == 4 else 0.0098
        rs = (r0, r0 * 0.88, r0 * 0.78)
        if n == 4 and i == 0:
            rs = tuple(r * 0.86 for r in rs)
        fan = (s - 0.5) * 0.55 * spread
        wob = wriggle * math.sin(t * math.tau + i * 1.9)
        c = 0.0 if point and i == n - 1 else curl
        if curls is not None:
            c = curls[i]
        rs = tuple(r * fat for r in rs)
        curl_j = [0.1 + 0.14 * max(0.0, wob) + c * 1.25, 0.08 + 0.16 * max(0.0, wob) + c * 1.45, 0.06 + c * 1.0]
        lean = wriggle * 0.03 * math.cos(t * math.tau + i)
        finger(m, (x, 0.093, 0.0), (fan + wob * 0.07) * (1.0 - 0.6 * min(c, 1.0)), lens[i], rs, curl_j, lean)
    # Thumb: from the heel, out to the side, curling slightly across.
    tw = wriggle * math.sin(t * math.tau + 4.0)
    a = Vector((0.036, 0.022, 0.006))
    b = a + Vector((0.026, 0.026, 0.008))
    # Tucked in (fist, point), the thumb lies up along the side of the curled index finger,
    # still a whole digit, rather than folding out of sight.
    c = b + Vector((0.016 + 0.004 * tw - 0.016 * thumb_in, 0.024 + 0.002 * thumb_in, 0.006 + 0.008 * thumb_in))
    d = c + Vector((0.008 - 0.012 * thumb_in, 0.02 + 0.002 * thumb_in, 0.004 + 0.006 * thumb_in))
    if thumb_up > 0.0:
        # A thumbs up: the thumb rises straight out of the top of the fist.
        k = thumb_up
        b = b.lerp(a + Vector((0.022, 0.04, 0.014)), k)
        c = c.lerp(b + Vector((0.002, 0.042, 0.004)), k)
        d = d.lerp(c + Vector((-0.002, 0.03, -0.002)), k)
    tf = fat * (1.0 + 0.2 * thumb_up)  # a raised thumb is the whole point: make it read
    m.cap(a, b, 0.0125 * tf)
    m.cap(b, c, 0.0105 * tf)
    m.cap(c, d, 0.0092 * tf)
    m.ball(d, 0.009 * tf)
    o = m.mesh()

    def crease(p):
        if p.z < 0.006:
            return p
        k = 0.0
        # Life line round the thumb mound, heart and head lines across the palm.
        d1 = abs(((p.x - 0.012) / 0.034) ** 2 + ((p.y - 0.012) / 0.06) ** 2 - 1.0)
        if p.y < 0.07 and p.x < 0.04:
            k += 0.0028 * bm.smoothstep(0.1, 0.0, d1)
        d2 = abs(p.y - 0.079 - 0.12 * p.x)
        if abs(p.x) < 0.042:
            k += 0.0024 * bm.smoothstep(0.0035, 0.0, d2)
        d3 = abs(p.y - 0.062 + 0.18 * (p.x - 0.01))
        if -0.03 < p.x < 0.035:
            k += 0.002 * bm.smoothstep(0.003, 0.0, d3)
        return p - Vector((0, 0, k))

    bm.deform(o, crease)
    sleeve = bm.hand_sleeve()[0]
    bm.turned(sleeve, None, (0.0, -0.018, -0.002), Vector((1.05, 0.75, 1.2)))
    if turn:
        from mathutils import Quaternion
        q = Quaternion((0.0, 1.0, 0.0), turn)
        bm.turned(o, q)
        bm.turned(sleeve, q)
    return o, sleeve


def material(name, color, rough=0.8, dents=1.0, scale=1.0):
    """Matte plasticine: no sheen, thumbprint dents and fine smudges pressed into it."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    p = nt.nodes["Principled BSDF"]
    p.inputs["Base Color"].default_value = (*color, 1.0)
    p.inputs["Roughness"].default_value = rough
    p.inputs["Specular IOR Level"].default_value = 0.25
    vor = nt.nodes.new("ShaderNodeTexVoronoi")
    vor.inputs["Scale"].default_value = 45.0 * scale
    vor.feature = "SMOOTH_F1"
    noi = nt.nodes.new("ShaderNodeTexNoise")
    noi.inputs["Scale"].default_value = 260.0 * scale
    noi.inputs["Detail"].default_value = 6.0
    mix = nt.nodes.new("ShaderNodeMath")
    mix.operation = "MULTIPLY_ADD"
    mix.inputs[1].default_value = 0.35
    nt.links.new(noi.outputs["Fac"], mix.inputs[0])
    nt.links.new(vor.outputs["Distance"], mix.inputs[2])
    bump = nt.nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.6 * dents
    bump.inputs["Distance"].default_value = 0.0015
    nt.links.new(mix.outputs[0], bump.inputs["Height"])
    nt.links.new(bump.outputs["Normal"], p.inputs["Normal"])
    return mat


def lumpy(o, amp=0.0006, freq=70.0):
    """Hand-pressed unevenness, so the hand reads as modelled rather than smooth."""
    def f(q):
        return q + Vector((0.6 * bm.noise.noise(q * freq + Vector((7, 3, 1))), 0.0, bm.noise.noise(q * freq))) * amp

    bm.deform(o, f)


def light(kind, loc, energy, color, size=0.05, back=False):
    if back:
        loc = (-loc[0], loc[1], -loc[2])
    d = bpy.data.lights.new(kind + "l", kind)
    d.energy = energy
    d.color = color
    if kind == "AREA":
        d.size = size
    o = bpy.data.objects.new(kind, d)
    o.location = loc
    bpy.context.scene.collection.objects.link(o)
    o.rotation_euler = (Vector((0, 0.06, 0)) - Vector(loc)).to_track_quat("-Z", "Y").to_euler()


def render(fingers, t, wriggle, path, back=False, **pose):
    bm.reset()
    hand, sleeve = build_hand(fingers, t, wriggle, **pose)
    for o in (hand, sleeve):
        bpy.ops.object.select_all(action="DESELECT")
        o.select_set(True)
        bpy.context.view_layer.objects.active = o
        bpy.ops.object.shade_smooth()
    lumpy(hand, 0.0011, 45.0)
    hand.data.materials.append(material("clay", (0.82, 0.42, 0.27), rough=0.85))
    lumpy(sleeve, 0.0012, 40.0)
    sleeve.data.materials.append(material("cuffclay", (0.2, 0.15, 0.32), rough=0.9, dents=1.6, scale=0.6))
    sc = bpy.context.scene
    cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
    cam.data.type = "ORTHO"
    cam.data.ortho_scale = 0.27
    cam.location = (0.006, 0.07, 0.5)
    if back:
        # Seen from behind, as you hold your hand out in front of you: knuckles towards your eyes.
        cam.location = (-0.006, -0.06, -0.48)
        cam.rotation_euler = (Vector((-0.006, 0.07, 0.0)) - Vector(cam.location)).to_track_quat("-Z", "Y").to_euler()
    sc.collection.objects.link(cam)
    sc.camera = cam
    light("AREA", (-0.25, 0.35, 0.35), 2.0, (1.0, 0.9, 0.78), 0.08, back)  # warm key, upper left
    light("AREA", (0.3, -0.1, 0.25), 0.25, (0.55, 0.6, 1.0), 0.3, back)  # cool fill from low right
    light("AREA", (0.05, 0.3, -0.25), 1.8, (0.75, 0.7, 1.0), 0.1, back)  # rim from behind
    sc.world = bpy.data.worlds.new("w")
    sc.world.use_nodes = True
    sc.world.node_tree.nodes["Background"].inputs[0].default_value = (0.02, 0.018, 0.03, 1)
    sc.render.engine = "CYCLES"
    sc.cycles.device = "CPU"
    sc.cycles.samples = int(os.environ.get("HANDS_SAMPLES", "64"))
    sc.render.film_transparent = True
    sc.render.resolution_x, sc.render.resolution_y = W * 2, H * 2
    sc.render.filepath = path
    sc.view_settings.view_transform = "Standard"
    bpy.ops.render.render(write_still=True)


# --------------------------------------------------------------------- pixel art


BAYER = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]
INK = (34, 20, 30)


def pixelate(paths, outs, colors=18):
    frames = []
    for p in paths:
        im = Image.open(p).convert("RGBA").resize((W, H), Image.BOX)
        frames.append(im)
    # One palette for every frame so the animation does not shimmer.
    strip = Image.new("RGB", (W * len(frames), H))
    for i, f in enumerate(frames):
        bg = Image.new("RGB", (W, H), (200, 150, 120))
        bg.paste(f, mask=f.split()[3])
        strip.paste(bg, (i * W, 0))
    pal = strip.quantize(colors, method=Image.Quantize.MEDIANCUT)
    lut = pal.getpalette()[: colors * 3]
    cols = [tuple(lut[i * 3 : i * 3 + 3]) for i in range(colors)]

    def nearest(c):
        return min(cols, key=lambda q: (q[0] - c[0]) ** 2 * 3 + (q[1] - c[1]) ** 2 * 4 + (q[2] - c[2]) ** 2 * 2)

    cache = {}
    for f, out in zip(frames, outs):
        px = f.load()
        res = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        rp = res.load()
        solid = [[px[x, y][3] > 110 for x in range(W)] for y in range(H)]
        for y in range(H):
            for x in range(W):
                if not solid[y][x]:
                    continue
                r, g, b, _ = px[x, y]
                d = (BAYER[y % 4][x % 4] / 16.0 - 0.5) * 8
                c = (min(255, max(0, int(r + d))), min(255, max(0, int(g + d))), min(255, max(0, int(b + d))))
                key = (c[0] >> 2, c[1] >> 2, c[2] >> 2)
                if key not in cache:
                    cache[key] = nearest(c)
                rp[x, y] = (*cache[key], 255)
        # Ink outline: every solid pixel that touches empty space.
        for y in range(H):
            for x in range(W):
                if not solid[y][x]:
                    continue
                edge = any(not (0 <= x + dx < W and 0 <= y + dy < H and solid[y + dy][x + dx]) for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)))
                if edge and y < H - 2:
                    rp[x, y] = (*INK, 255)
        res.save(out)
        print("wrote", out)


def main():
    os.makedirs(OUT, exist_ok=True)
    tmp = "/tmp/hand_renders"
    os.makedirs(tmp, exist_ok=True)
    jobs = [(6, i / 4.0, 1.0, f"six_{i}", {}) for i in range(4)] + [(5, i / 2.0, 0.12, f"five_{i}", {}) for i in range(2)]
    # Backs of the hand, for walking, striking, reaching and grabbing.
    jobs += [
        (5, 0.0, 0.0, "rest", dict(back=True, curl=0.3, spread=0.6)),
        (5, 0.0, 0.0, "half", dict(back=True, curl=0.7, spread=0.4, thumb_in=0.4)),
        (5, 0.0, 0.0, "fist", dict(back=True, curl=1.25, spread=0.2, thumb_in=1.0)),
        (5, 0.0, 0.0, "open", dict(back=True, curl=0.0, spread=1.3)),
        (5, 0.0, 0.0, "point", dict(back=True, curl=1.2, spread=0.3, thumb_in=0.9, point=True)),
    ]
    # Emotes (fphands.rs, the hand wheel), posed from James's photos and video of his own
    # hand: thumbs up, finger counting, the wiggle, the wave; then peace, rock on and beckon.
    F = 1.5  # a finger folded right down into the palm
    jobs += [
        (5, 0.0, 0.0, "thumb", dict(back=True, curls=[1.6] * 4, thumb_up=1.0, spread=0.2, turn=0.9)),
        (5, 0.0, 0.0, "peace", dict(back=True, curls=[F, F, 0.0, 0.0], thumb_in=1.0, spread=1.4)),
        (5, 0.0, 0.0, "rock", dict(back=True, curls=[0.0, F, F, 0.0], thumb_in=1.0, spread=1.0)),
        (5, 0.0, 0.0, "three", dict(back=True, curls=[F, 0.0, 0.0, 0.0], thumb_in=1.0, spread=1.0)),
        (5, 0.0, 0.0, "four", dict(back=True, curls=[0.0] * 4, thumb_in=1.0, spread=0.9)),
        (5, 0.0, 0.0, "flop", dict(back=True, curls=[0.45, 0.4, 0.35, 0.3], spread=1.1)),
    ]
    jobs += [(5, i / 4.0, 0.8, f"wig_{i}", dict(back=True, curl=0.12, spread=1.1)) for i in range(4)]
    # Beckoning is palm towards you, the index finger curling in: come here.
    jobs += [(5, 0.0, 0.0, f"beck_{i}", dict(curls=[F, F, F, c], thumb_in=1.0, spread=0.4)) for i, c in enumerate((0.0, 0.7, 1.4))]
    raws, outs = [], []
    for fingers, t, wr, name, pose in jobs:
        raw = os.path.join(tmp, name + ".png")
        render(fingers, t, wr, raw, **pose)
        if pose.get("back"):
            # The camera's up is the arm, so turn the picture the right way round.
            Image.open(raw).rotate(180).save(raw)
        raws.append(raw)
        outs.append(os.path.join(OUT, name + ".png"))
    pixelate(raws, outs)


if __name__ == "__main__":
    main()
