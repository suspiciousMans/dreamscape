"""Build Dreamscape's sculpted models in Blender and export them for the game.

Run with Blender's Python module (`pip install bpy`) or inside Blender:

    python3 tools/blender/build_models.py            # writes dreamscape2/assets/models/dreamscape.obj
    python3 tools/blender/build_models.py --blend out.blend   # also saves the scene to open in Blender
    python3 tools/blender/build_models.py --only LevSkull,TallHead --preview shots/

Every part is authored straight in game axes (+Y up, +Z forward, +X to the side) with
its origin on the joint the game hangs it from, at one unit of the creature's scale
(see dreamscape2/src/blend.rs and the draw code in scene.rs). The shapes are grown out
of metaballs (organic unions, with negative balls carving sockets and mouths), lathed
profiles (robes, hats, bells) and swept tubes, then decimated to a light low-poly mesh
that suits the game's pixelated look and keeps the web build fast.
"""

import argparse
import math
import os
import sys

import bpy  # noqa: E402  (bpy first: it makes bmesh and mathutils importable)
import bmesh
from mathutils import Matrix, Quaternion, Vector, noise

TAU = math.tau
K = 1.0 / 0.5739  # metaball radius for a lone ball to show radius 1 at threshold 0.6

# ---------------------------------------------------------------------------------
# Scene helpers
# ---------------------------------------------------------------------------------


def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def link(obj):
    bpy.context.scene.collection.objects.link(obj)
    return obj


def V(*a):
    return Vector(a if len(a) == 3 else a[0])


class Meta:
    """A metaball field. Sizes are the visible radii / half-extents you want."""

    def __init__(self, res=0.1, thresh=0.6):
        self.mb = bpy.data.metaballs.new("mb")
        self.mb.resolution = res
        self.mb.render_resolution = res
        self.mb.threshold = thresh
        self.obj = link(bpy.data.objects.new("mb", self.mb))

    def ball(self, c, r, neg=False, stiff=2.0):
        e = self.mb.elements.new(type="BALL")
        e.co = V(c)
        e.radius = r * K
        e.use_negative = neg
        e.stiffness = stiff
        return self

    def ell(self, c, half, rot=None, neg=False, stiff=2.0):
        """An ellipsoid with half-extents `half`, optionally turned by quaternion `rot`."""
        m = max(half)
        e = self.mb.elements.new(type="ELLIPSOID")
        e.co = V(c)
        e.radius = m * K
        e.size_x, e.size_y, e.size_z = (h / m for h in half)
        if rot is not None:
            e.rotation = rot
        e.use_negative = neg
        e.stiffness = stiff
        return self

    def cap(self, a, b, r, neg=False, stiff=2.0):
        """A capsule of radius `r` from `a` to `b`."""
        a, b = V(a), V(b)
        d = b - a
        e = self.mb.elements.new(type="CAPSULE")
        e.co = (a + b) * 0.5
        e.radius = r * K
        e.size_x = d.length * 0.5
        e.rotation = Vector((1, 0, 0)).rotation_difference(d.normalized()) if d.length > 1e-6 else Quaternion()
        e.use_negative = neg
        e.stiffness = stiff
        return self

    def chain(self, pts, r0, r1, neg=False):
        n = len(pts) - 1
        for i in range(n):
            u = i / max(n - 1, 1)
            self.cap(pts[i], pts[i + 1], r0 + (r1 - r0) * u, neg)
        return self

    def mesh(self):
        dg = bpy.context.evaluated_depsgraph_get()
        me = bpy.data.meshes.new_from_object(self.obj.evaluated_get(dg))
        bpy.data.objects.remove(self.obj)
        return link(bpy.data.objects.new("part", me))


def from_bmesh(bm, name="part"):
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    return link(bpy.data.objects.new(name, me))


def grid_mesh(rows, closed_u=True, cap_start=None, cap_end=None):
    """Mesh from rows of points (each row a ring). Caps close the first/last ring at a point."""
    bm = bmesh.new()
    vrows = [[bm.verts.new(p) for p in row] for row in rows]
    n = len(rows[0])
    for i in range(len(vrows) - 1):
        a, b = vrows[i], vrows[i + 1]
        for j in range(n if closed_u else n - 1):
            k = (j + 1) % n
            bm.faces.new((a[j], a[k], b[k], b[j]))
    if cap_start is not None:
        c = bm.verts.new(cap_start)
        for j in range(n):
            bm.faces.new((vrows[0][(j + 1) % n], vrows[0][j], c))
    if cap_end is not None:
        c = bm.verts.new(cap_end)
        for j in range(n):
            bm.faces.new((vrows[-1][j], vrows[-1][(j + 1) % n], c))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    return from_bmesh(bm)


def lathe(profile, segs=24, shape=None, cap_top=True, cap_bottom=True):
    """Spin a profile [(y, r), ...] (top to bottom) round the Y axis.

    `shape(theta, y, r, u)` may return (r, y, dz) to fold, tatter or lean the surface;
    u runs 0 at the top of the profile to 1 at the bottom."""
    rows = []
    n = len(profile)
    for i, (y, r) in enumerate(profile):
        u = i / max(n - 1, 1)
        row = []
        for j in range(segs):
            th = j / segs * TAU
            rr, yy, dz = r, y, 0.0
            if shape:
                rr, yy, dz = shape(th, y, r, u)
            # theta 0 points forward (+Z), increasing towards +X.
            row.append(Vector((math.sin(th) * rr, yy, math.cos(th) * rr + dz)))
        rows.append(row)
    top = Vector((0, profile[0][0], 0)) if cap_top else None
    bot = Vector((0, profile[-1][0], 0)) if cap_bottom else None
    return grid_mesh(rows, True, top, bot)


def sweep(path, radius, sides=8, tip=True, base=True):
    """A tube along `path` with radius(u) for u in 0..1."""
    path = [V(p) for p in path]
    rows = []
    prev_n = None
    for i, p in enumerate(path):
        t = (path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]).normalized()
        if prev_n is None:
            up = Vector((0, 1, 0)) if abs(t.y) < 0.9 else Vector((1, 0, 0))
            prev_n = t.cross(up).normalized()
        nrm = (prev_n - t * prev_n.dot(t)).normalized()
        prev_n = nrm
        bin_ = t.cross(nrm)
        r = radius(i / (len(path) - 1))
        rows.append([p + (nrm * math.cos(j / sides * TAU) + bin_ * math.sin(j / sides * TAU)) * r for j in range(sides)])
    return grid_mesh(rows, True, path[0] if base else None, path[-1] if tip else None)


def cone(a, b, r, sides=6):
    return sweep([a, b], lambda u: r * (1 - u) + 0.001, sides, tip=True, base=True)


def join(*objs):
    objs = [o for o in objs if o is not None]
    bpy.ops.object.select_all(action="DESELECT")
    for o in objs:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objs[0]
    if len(objs) > 1:
        bpy.ops.object.join()
    return objs[0]


def apply_mods(obj):
    dg = bpy.context.evaluated_depsgraph_get()
    me = bpy.data.meshes.new_from_object(obj.evaluated_get(dg))
    obj.modifiers.clear()
    old = obj.data
    obj.data = me
    bpy.data.meshes.remove(old)
    return obj


def deform(obj, f):
    """Move every vertex: f(Vector) -> Vector."""
    for v in obj.data.vertices:
        v.co = f(v.co.copy())
    obj.data.update()
    return obj


def lumps(obj, amp, scale, seed=0.0, mask=None):
    """Push the surface in and out along its normals with smooth noise."""
    obj.data.update()
    off = Vector((seed * 13.1, seed * 7.7, seed * 3.3))
    for v in obj.data.vertices:
        w = 1.0 if mask is None else mask(v.co)
        if w <= 0:
            continue
        n = noise.noise(v.co * scale + off)
        v.co += v.normal * n * amp * w
    obj.data.update()
    return obj


def remesh(obj, voxel):
    m = obj.modifiers.new("r", "REMESH")
    m.mode = "VOXEL"
    m.voxel_size = voxel
    return apply_mods(obj)


def smooth(obj, factor=0.5, iters=2):
    m = obj.modifiers.new("s", "SMOOTH")
    m.factor = factor
    m.iterations = iters
    return apply_mods(obj)


def decimate(obj, tris):
    obj.data.calc_loop_triangles()
    have = len(obj.data.loop_triangles)
    if have > tris:
        m = obj.modifiers.new("d", "DECIMATE")
        m.ratio = tris / have
        m.use_collapse_triangulate = True
        apply_mods(obj)
    return obj


def mirror_x(obj):
    m = obj.modifiers.new("m", "MIRROR")
    m.use_axis = (True, False, False)
    m.use_bisect_axis = (True, False, False)
    m.use_clip = True
    m.merge_threshold = 0.001
    return apply_mods(obj)


def bend(p, k, axis_y=True):
    """Bend forward (+Z) more the higher up (y) a point is: k radians per unit."""
    a = p.y * k
    return Vector((p.x, p.y * math.cos(a) - 0.0, p.z + p.y * math.sin(a))) if axis_y else p


def smoothstep(a, b, x):
    t = min(max((x - a) / (b - a), 0.0), 1.0)
    return t * t * (3 - 2 * t)


def rot_x(a):
    return Quaternion((1, 0, 0), a)


def rot_y(a):
    return Quaternion((0, 1, 0), a)


def rot_z(a):
    return Quaternion((0, 0, 1), a)


# ---------------------------------------------------------------------------------
# Giants. Units are the giant's scale `s` (or `hs` for the leviathan's head).
# ---------------------------------------------------------------------------------


def lev_skull():
    # Origin at the neck joint; the skull reaches forward into a long hooked snout.
    m = Meta(res=0.45)
    m.ell((0, 1.2, 1.0), (4.4, 4.0, 6.4))  # cranium
    m.ell((0, 3.4, 0.0), (2.6, 1.8, 5.0), rot_x(0.25))  # crest swelling over the brain
    m.cap((0, 0.6, 5.0), (0, -1.0, 12.5), 2.4)  # snout
    m.cap((0, -1.0, 12.5), (0, -2.6, 16.0), 1.5)
    m.cap((0, -2.6, 16.0), (0, -4.6, 17.0), 1.1)  # the hook
    for sd in (-1, 1):
        m.ell((sd * 4.2, 2.8, 3.6), (1.2, 1.1, 3.6), rot_y(sd * -0.2))  # brow ridges
        m.ell((sd * 4.2, -1.2, 1.4), (0.9, 1.8, 2.8))  # cheek flanges
        m.cap((sd * 2.6, -1.6, 4.0), (sd * 1.8, -2.2, 11.0), 0.9)  # upper jaw rims
        # Sockets for the eyes the game draws, two down each side.
        m.ball((sd * 3.9, 1.7, 6.0), 1.75, neg=True)
        m.ball((sd * 3.4, 1.35, 2.8), 1.25, neg=True)
        # Nostril pits.
        m.ball((sd * 1.2, 1.3, 13.0), 0.7, neg=True)
    m.cap((0, -3.6, 4.0), (0, -3.2, 11.0), 1.8, neg=True)  # the mouth's hollow
    m.ell((0, 1.0, -4.0), (3.6, 3.4, 3.0))  # where the neck meets the skull
    o = m.mesh()
    lumps(o, 0.18, 0.6, 1.0)
    return o, 2000, 40


def lev_teeth():
    # Bone-coloured: the crest of spines and the needles of the upper jaw (head frame).
    spines = []
    for k in range(5):
        z = 5.0 - k * 2.3
        y = 4.6 + 0.6 * math.sin(k * 0.9)
        spines.append(cone((0, y - 0.6, z), (0, y + 2.6 - k * 0.2, z - 2.4), 0.9 - k * 0.08))
    # Upper teeth: needles hanging from the snout rims.
    teeth = []
    for sd in (-1, 1):
        for k in range(7):
            u = 0.12 + k * 0.12
            z = 4.5 + u * 10.5
            y = -1.8 - u * 1.4
            x = sd * (2.5 - u * 1.2)
            ln = (2.6 - u) * 1.3
            teeth.append(cone((x, y + 0.5, z), (x * 0.95, y - ln, z + 0.35), 0.38, 5))
    return join(*spines, *teeth), 600, 30


def lev_jaw():
    # Origin at the hinge; the jaw runs along +Z, teeth pointing up (+Y).
    m = Meta(res=0.35)
    for sd in (-1, 1):
        m.chain([(sd * 2.2, 0.0, 0.0), (sd * 2.0, -0.3, 5.0), (sd * 1.1, -0.4, 10.5), (0, -0.2, 14.0)], 1.0, 0.6)
    m.ell((0, -0.7, 12.5), (1.0, 0.8, 1.8))  # chin
    m.cap((0, 0.6, 1.5), (0, 0.4, 10.0), 0.9, neg=True)  # hollow between the rami
    o = m.mesh()
    lumps(o, 0.12, 0.8, 2.0)
    return o, 700, 40


def lev_jaw_teeth():
    teeth = []
    for sd in (-1, 1):
        for k in range(7):
            u = 0.1 + k * 0.12
            z = 1.5 + u * 12.0
            x = sd * (2.3 - u * 2.0)
            ln = (2.6 - u) * 1.3
            teeth.append(cone((x, 0.4, z), (x * 0.9, 0.6 + ln, z + 0.5), 0.36, 5))
    return join(*teeth), 300, 30


def lev_segment():
    # Replaces one stretched sphere of the body chain: unit radius 0.5 across, y -0.5..0.5,
    # drawn round its own axis at any roll, so it is ringed, not sided.
    def shape(th, y, r, u):
        ridge = 1.0 + 0.10 * math.cos(y * TAU * 2.0) ** 8
        knob = 1.0 + 0.05 * max(0.0, math.cos(th * 6)) ** 6 * max(0.0, 1 - abs(y) * 2.5)
        return r * ridge * knob, y, 0.0

    prof = [(0.5, 0.0)]
    for i in range(1, 16):
        y = 0.5 - i / 16
        prof.append((y, 0.5 * math.sqrt(max(0.0, 1 - (2 * y) ** 2)) ** 0.8))
    prof.append((-0.5, 0.0))
    o = lathe(prof, 14, shape, cap_top=False, cap_bottom=False)
    return o, 400, 50


def hollow_skull():
    # Origin at the head joint; a long starved skull looking along +Z.
    m = Meta(res=0.35)
    m.ell((0, 0.6, 0.6), (3.6, 3.2, 4.0))  # cranium
    m.ell((0, 0.9, 3.6), (3.3, 3.2, 2.0))  # the flat face its eyes crowd
    m.cap((0, -1.0, 2.0), (0, -2.0, 5.0), 1.8)  # muzzle
    for sd in (-1, 1):
        m.ell((sd * 2.8, -0.4, 3.2), (0.9, 1.6, 2.2))  # cheekbones jutting
        m.ell((sd * 3.4, 1.0, 0.8), (1.0, 1.6, 2.2), neg=True)  # sunken temples
    m.ell((0, 3.2, 0.0), (2.0, 1.2, 3.6))  # ridge over the crown
    # Sockets for its cluster of eyes (positions match scene.rs).
    spots = [(0.0, 1.4, 1.5), (-2.3, 0.7, 1.0), (2.4, 0.9, 1.1), (-1.2, -1.0, 0.8), (1.3, -0.9, 0.75), (-0.6, 3.0, 0.65), (1.8, 2.8, 0.6)]
    for x, y, r in spots:
        m.ball((x, y, 6.0), r * 0.95, neg=True)
    m.cap((0, -2.6, 2.5), (0, -2.8, 6.0), 1.2, neg=True)  # mouth
    o = m.mesh()
    horns = [cone((sd * 1.8, 2.6, -1.0), (sd * 3.8, 5.8, -4.5), 0.8, 6) for sd in (-1, 1)]
    o = join(o, *horns)
    lumps(o, 0.14, 0.9, 3.0)
    return o, 1500, 40


def hollow_jaw():
    # Origin at the jaw joint (head frame); hangs slack down and forward to (0,-9,3).
    d = Vector((0, -9, 3))
    m = Meta(res=0.25)
    for sd in (-1, 1):
        m.chain([(sd * 1.3, 0, 0), (sd * 1.1, -3.5, 1.4), (sd * 0.4, -8.0, 2.8)], 0.7, 0.45)
    m.ell((0, -8.6, 3.0), (0.9, 0.8, 0.8))
    o = m.mesh()
    teeth = []
    for sd in (-1, 1):
        for k in range(5):
            u = 0.2 + k * 0.15
            p = Vector((sd * (1.2 - u * 0.8), 0, 0)) + d * u
            teeth.append(cone(p + Vector((0, 0, 0.3)), p + Vector((0, 0.3, 1.6 - u * 0.6)), 0.25, 5))
    o = join(o, *teeth)
    return o, 600, 40


def tall_head():
    # Centred on the head; a small smooth egg too long for itself, one eye, a wide thin smile.
    m = Meta(res=0.18)
    m.ell((0, 0.4, 0), (2.2, 4.4, 2.5))
    m.ell((0, -2.6, 0.6), (1.6, 1.8, 1.9))  # the long jaw
    m.ball((0, 1.0, 2.25), 1.15, neg=True)  # the one socket
    o = m.mesh()
    remesh(o, 0.16)
    # The smile: a thin groove cut round the lower face, rising at its ends.
    def carve(p):
        if p.z <= 0.2:
            return p
        a = math.atan2(p.x, p.z)
        y0 = -1.9 + 0.9 * (a / 1.25) ** 2
        w = max(0.0, 1 - abs(p.y - y0) / 0.16) * smoothstep(1.35, 1.05, abs(a))
        return p - Vector((p.x, 0, p.z)).normalized() * 0.32 * w

    deform(o, carve)
    smooth(o, 0.3, 1)
    return o, 1000, 50


def tall_ribs():
    # Centred on the ribcage (torso frame: +Y up the spine, +Z forward), half 4.5 x 9.5 x 3.5.
    m = Meta(res=0.3)
    m.cap((0, -9.0, -2.8), (0, 9.5, -2.4), 0.9)  # spine
    m.cap((0, -1.0, 3.2), (0, 7.5, 2.8), 0.6)  # sternum
    for k in range(8):
        y = 7.5 - k * 2.0
        w = 4.3 * math.sin(math.pi * (0.25 + 0.75 * (k + 0.5) / 8)) * (1.0 - 0.15 * k / 8)
        pts = []
        for j in range(9):
            a = j / 8 * math.pi  # back (0) round to front (pi)
            pts.append((w * math.sin(a), y - 1.2 * math.sin(a) - 0.3 * j / 8, -2.6 * math.cos(a) + 0.5))
        for sd in (-1, 1):
            m.chain([(sd * x, yy, z) for x, yy, z in pts[: 9 if k < 6 else 7]], 0.5, 0.38)
    o = m.mesh()
    return o, 1600, 40


def tall_pelvis():
    m = Meta(res=0.22)
    m.ell((0, -0.4, 0), (1.6, 2.0, 1.4))
    for sd in (-1, 1):
        m.ell((sd * 2.6, 0.9, -0.2), (1.8, 1.8, 0.8), rot_z(sd * 0.5))  # iliac wings
        m.ball((sd * 2.9, -1.4, 0.4), 0.9)  # hip sockets
    m.ball((0, -0.4, 1.4), 1.0, neg=True)
    o = m.mesh()
    return o, 500, 40


def peer_face():
    # Centred on the head (half 15 x 23 x 15); it only ever shows from the eyes up, but its
    # long gaunt face runs down into the fog.
    m = Meta(res=0.9)
    m.ell((0, 0, 0), (14.0, 22.0, 13.5))
    m.ell((0, 12.6, 10.0), (12.5, 2.8, 4.4))  # heavy brow
    for sd in (-1, 1):
        m.ell((sd * 9.0, 1.5, 9.5), (4.4, 3.2, 4.4))  # cheekbones
        m.ell((sd * 11.5, -8.0, 7.0), (3.0, 7.0, 4.0), neg=True)  # hollow cheeks
        m.ell((sd * 13.0, 13.0, 3.0), (3.0, 5.0, 5.0), neg=True)  # sunken temples
        m.ball((sd * 6.5, 8.5, 12.4), 3.4, neg=True)  # eye sockets
    m.ball((3.0, 17.5, 11.6), 1.7, neg=True)  # the third socket
    m.cap((0, 10.0, 12.6), (0, -1.5, 15.6), 1.8)  # long crack of a nose
    m.ell((0, -14.0, 9.0), (6.5, 6.0, 5.0))  # chin
    m.cap((-5.0, -8.5, 12.0), (5.0, -8.5, 12.0), 0.9, neg=True)  # thin mouth
    o = m.mesh()
    lumps(o, 0.5, 0.18, 4.0)
    return o, 2400, 45


def watch_bell():
    # Unit bell (radius 0.5 across, top at y 0.5): a ribbed dome with a scalloped, torn rim,
    # thick enough to hold its shape from below.
    outer = []
    for i in range(14):
        a = i / 13 * (math.pi * 0.62)
        outer.append((0.455 * math.cos(a), 0.455 * math.sin(a)))
    prof = [(y, r) for y, r in outer]
    prof += [(-0.22, 0.47), (-0.24, 0.40), (-0.12, 0.36)]
    for i in range(1, 8):
        a = (1 - i / 8) * (math.pi * 0.5)
        prof.append((0.40 * math.cos(a) - 0.06, 0.36 * math.sin(a)))

    def shape(th, y, r, u):
        rib = 1.0 + 0.03 * math.cos(th * 12) * smoothstep(0.42, 0.1, y)
        torn = 0.0
        if y < -0.05:
            torn = -0.08 * (0.5 + 0.5 * math.cos(th * 10)) - 0.04 * noise.noise(Vector((th * 3, 0, 0)))
        return r * rib, y + torn * (u > 0.6), 0.0

    return lathe(prof, 40, shape, cap_top=True, cap_bottom=True), 1400, 40


def watch_mass():
    m = Meta(res=0.45)
    m.ell((0, 0.3, 0), (5.4, 3.3, 5.4))
    for k in range(9):
        a = k * 2.4
        rr = 3.2 + 1.2 * math.sin(k * 1.7)
        m.ball((math.cos(a) * rr, 0.6 - 1.2 * math.sin(k * 0.8) ** 2, math.sin(a) * rr), 1.7 + 0.5 * math.sin(k))
    o = m.mesh()
    lumps(o, 0.3, 0.4, 5.0)
    return o, 900, 40


# ---------------------------------------------------------------------------------
# Dream people. Origin at the feet unless noted, metres.
# ---------------------------------------------------------------------------------


def robe_shape(folds=7, depth=0.06, tatter=0.0, seed=0.0):
    def shape(th, y, r, u):
        f = 1.0 + depth * math.sin(th * folds + seed + y * 0.6) * u
        yy = y
        if tatter and u > 0.92:
            yy += tatter * (0.5 + 0.5 * math.sin(th * 9 + seed)) * (0.6 + 0.4 * noise.noise(Vector((th * 2.0, seed, 0))))
        return r * f, yy, 0.0

    return shape


def keeper_robe():
    # A tall robe with a hood thrown up, 0..3.6 high (drawn x breathe on Y).
    prof = [(3.55, 0.0), (3.5, 0.28), (3.3, 0.45), (2.95, 0.5), (2.75, 0.62), (2.45, 0.66), (1.6, 0.62), (0.8, 0.70), (0.2, 0.82), (0.0, 0.86)]
    body = lathe(prof, 28, robe_shape(7, 0.08, 0.06, 1.0), cap_top=True, cap_bottom=True)
    # Hollow the front of the hood where the mask sits.
    def hood(p):
        if p.y > 2.85 and p.z > 0.1:
            w = smoothstep(2.85, 3.15, p.y) * smoothstep(0.1, 0.45, p.z) * smoothstep(0.45, 0.0, abs(p.x))
            return p - Vector((0, 0, 0.32 * w))
        return p

    deform(body, hood)
    sleeves = [sweep([(sd * 0.55, 2.6, 0.0), (sd * 0.68, 2.1, 0.35), (sd * 0.62, 1.8, 0.7)], lambda u: 0.16 + 0.12 * u, 8) for sd in (-1, 1)]
    return join(body, *sleeves), 900, 35


def keeper_mask():
    # A pale long mask, centred where the old gem head sat, facing +Z.
    m = Meta(res=0.04)
    m.ell((0, 0, 0), (0.30, 0.44, 0.28))
    for sd in (-1, 1):
        m.ell((sd * 0.12, 0.08, 0.26), (0.07, 0.04, 0.08), neg=True)  # eye slits
    m.cap((0, -0.12, 0.27), (0, -0.30, 0.25), 0.025, neg=True)  # the seam down its chin
    o = m.mesh()
    deform(o, lambda p: Vector((p.x, p.y, p.z * (1.0 - 0.35 * smoothstep(0.0, -0.3, p.z)))))
    return o, 500, 35


def carto_coat():
    prof = [(2.1, 0.0), (2.08, 0.22), (2.0, 0.40), (1.85, 0.48), (1.4, 0.44), (1.0, 0.48), (0.4, 0.58), (0.05, 0.64), (0.0, 0.64)]
    coat = lathe(prof, 24, robe_shape(5, 0.05, 0.0, 2.0))
    # A high collar and a satchel on one hip.
    collar = lathe([(2.35, 0.36), (2.2, 0.38), (2.05, 0.34), (2.0, 0.32)], 18, None, cap_top=False, cap_bottom=False)
    satchel = Meta(res=0.03).ell((0.52, 0.95, 0.1), (0.12, 0.2, 0.24)).mesh()
    strap = sweep([(-0.38, 1.95, 0.05), (0.0, 1.5, 0.42), (0.5, 1.1, 0.2)], lambda u: 0.035, 5)
    return join(coat, collar, satchel, strap), 700, 35


def carto_head():
    m = Meta(res=0.025)
    m.ball((0, 0, 0), 0.3)
    m.cap((0, 0.02, 0.22), (0, -0.08, 0.44), 0.06)  # a long nose for peering at maps
    m.ell((0, -0.18, 0.1), (0.2, 0.12, 0.18))
    for sd in (-1, 1):
        m.ell((sd * 0.29, 0.0, 0.0), (0.05, 0.09, 0.06))
    return m.mesh(), 400, 40


def carto_hat():
    # Origin at the old brim (y 2.8): a wide floppy brim and a tall crown that bends over.
    prof = [(0.06, 0.4), (0.04, 0.78), (0.0, 0.82), (-0.04, 0.78), (-0.02, 0.4), (-0.04, 0.0)]

    def brim(th, y, r, u):
        droop = -0.08 * (0.5 + 0.5 * math.cos(th * 2 + 0.6)) * smoothstep(0.4, 0.8, r)
        return r, y + droop, 0.0

    b = lathe(prof, 28, brim, cap_top=True, cap_bottom=False)
    path = [Vector((0, 0.0, 0)), Vector((0, 0.35, 0.0)), Vector((0, 0.7, -0.05)), Vector((0, 0.95, -0.2)), Vector((0.05, 1.08, -0.45)), Vector((0.1, 1.05, -0.62))]
    crown = sweep(path, lambda u: 0.36 * (1 - u) ** 0.8 + 0.02, 12, tip=True, base=True)
    band = lathe([(0.16, 0.37), (0.15, 0.375), (0.06, 0.375), (0.05, 0.37)], 18, None, False, False)
    return join(b, crown, band), 600, 40


def lost_body():
    # Small, hunched, see-through: a hooded little cloak bowed forward, wisps at the hem.
    prof = [(1.25, 0.0), (1.2, 0.28), (1.0, 0.42), (0.6, 0.48), (0.25, 0.55), (0.0, 0.58)]
    o = lathe(prof, 22, robe_shape(6, 0.07, 0.12, 3.0))
    deform(o, lambda p: p + Vector((0, 0, 0.22 * smoothstep(0.3, 1.25, p.y))))
    return o, 500, 40


def lost_head():
    m = Meta(res=0.025)
    m.ball((0, 0, 0), 0.3)
    m.ell((0, -0.06, 0.08), (0.24, 0.2, 0.22))
    for sd in (-1, 1):
        m.ell((sd * 0.13, 0.04, 0.27), (0.08, 0.1, 0.06), neg=True)  # deep sad sockets
    return m.mesh(), 350, 40


def sleeper_body():
    # Lying along +Z (head end), centred on the body: a figure curled under a quilt.
    m = Meta(res=0.07)
    m.ell((0, 0, 0), (0.75, 0.42, 1.05))
    m.ell((0, 0.05, -0.85), (0.6, 0.38, 0.55))  # knees drawn up
    m.ell((0.1, 0.15, 0.55), (0.65, 0.36, 0.5))  # shoulders
    m.ell((0, -0.35, -1.45), (0.35, 0.25, 0.3))  # feet poking out
    o = m.mesh()
    # Quilt folds and a pillow edge.
    def quilt(p):
        ripple = 0.03 * math.sin(p.z * 9.0) * smoothstep(-0.2, 0.3, p.y)
        return p + Vector((0, ripple, 0))

    deform(o, quilt)
    pillow = Meta(res=0.05).ell((0, -0.15, 1.15), (0.6, 0.15, 0.32)).mesh()
    return join(o, pillow), 700, 35


def sleeper_head():
    m = Meta(res=0.02)
    m.ball((0, 0, 0), 0.25)
    m.cap((0, 0.0, 0.18), (0, -0.04, 0.27), 0.04)
    o = m.mesh()
    cap_path = [Vector((0, 0.1, 0)), Vector((0, 0.3, -0.05)), Vector((0.05, 0.42, -0.2)), Vector((0.12, 0.38, -0.42)), Vector((0.15, 0.25, -0.55))]
    cap = sweep(cap_path, lambda u: 0.27 * (1 - u) ** 0.9 + 0.02, 10)
    bobble = Meta(res=0.02).ball((0.15, 0.22, -0.58), 0.07).mesh()
    return join(o, cap, bobble), 500, 40


def ferry_robe():
    # Very tall and gaunt, ragged at the hem, shoulders hunched up round the hood.
    prof = [(3.25, 0.0), (3.2, 0.26), (3.05, 0.5), (2.8, 0.5), (2.0, 0.42), (1.0, 0.52), (0.3, 0.64), (0.0, 0.66)]
    o = lathe(prof, 26, robe_shape(9, 0.09, 0.28, 4.0))
    return o, 800, 35


def ferry_hood():
    # Centred on the old hood sphere (y 3.4): a deep pointed hood, its face lost in shadow.
    m = Meta(res=0.03)
    m.ell((0, 0, -0.02), (0.38, 0.42, 0.40))
    m.cap((0, 0.25, -0.15), (0, 0.62, -0.45), 0.12)  # the hood's point, falling back
    m.ell((0, -0.02, 0.36), (0.24, 0.30, 0.26), neg=True)  # the dark opening
    return m.mesh(), 500, 40


def person_robe():
    # Unit robe for the other dreamers: height 1 (scaled by their height), width 1.
    prof = [(0.84, 0.0), (0.82, 0.2), (0.77, 0.33), (0.66, 0.31), (0.55, 0.25), (0.48, 0.27), (0.25, 0.38), (0.06, 0.5), (0.0, 0.5)]
    o = lathe(prof, 24, robe_shape(7, 0.11, 0.035, 5.0))
    belt = lathe([(0.56, 0.262), (0.545, 0.268), (0.505, 0.268), (0.49, 0.262)], 20, None, False, False)
    return join(o, belt), 560, 35


def person_head():
    m = Meta(res=0.02)
    m.ell((0, 0, 0), (0.25, 0.29, 0.26))
    m.ell((0, -0.13, 0.07), (0.18, 0.14, 0.18))  # jaw
    m.cap((0, 0.0, 0.24), (0, -0.06, 0.3), 0.04)  # nose
    for sd in (-1, 1):
        m.ell((sd * 0.25, 0.0, -0.01), (0.04, 0.07, 0.05))  # ears
    m.cap((0, 0.27, -0.05), (0, -0.2, -0.05), 0.12)  # neck stub hidden in the robe
    return m.mesh(), 400, 40


def person_hair():
    # Origin at the head's centre: a cap of hair with a fringe and length down the back.
    m = Meta(res=0.025)
    m.ell((0, 0.1, -0.03), (0.31, 0.28, 0.32))
    m.ell((0, -0.14, -0.18), (0.28, 0.26, 0.15))  # down the back
    m.ell((0, -0.1, 0.24), (0.24, 0.24, 0.16), neg=True)  # the face shows through
    o = m.mesh()
    lumps(o, 0.02, 14.0, 6.0)
    return o, 400, 40


# ---------------------------------------------------------------------------------
# Critters.
# ---------------------------------------------------------------------------------


def wisp_flame():
    # A teardrop flame, centred, its tip curling up and back.
    def shape(th, y, r, u):
        tw = 0.5 + 0.5 * math.sin(th * 3 + y * 6.0)
        return r * (1.0 + 0.25 * tw * smoothstep(0.0, 0.5, y)), y, -0.25 * smoothstep(-0.1, 0.6, y) ** 2

    prof = [(0.62, 0.0), (0.5, 0.05), (0.35, 0.12), (0.15, 0.2), (0.0, 0.26), (-0.12, 0.27), (-0.22, 0.22), (-0.3, 0.12), (-0.33, 0.0)]
    return lathe(prof, 16, shape), 300, 50


def hopper_body():
    # Round bean body (half .375 x .35 x .4) with long ears laid back and stub feet.
    m = Meta(res=0.02)
    m.ell((0, 0, 0), (0.37, 0.34, 0.4))
    m.ell((0, 0.1, 0.18), (0.27, 0.22, 0.24))  # cheeks
    m.ball((0, 0.02, -0.4), 0.11)  # tail puff
    for sd in (-1, 1):
        m.ell((sd * 0.18, -0.3, 0.16), (0.09, 0.06, 0.13))  # front feet
        m.ell((sd * 0.22, -0.28, -0.18), (0.11, 0.07, 0.17))  # hind feet
        m.chain([(sd * 0.14, 0.28, 0.05), (sd * 0.2, 0.62, -0.1), (sd * 0.24, 0.86, -0.32)], 0.07, 0.05)  # ears
    return m.mesh(), 500, 40


def grazer_body():
    # Long shaggy body (half .6 x .45 x 1.0) with a hump and a short tail.
    m = Meta(res=0.05)
    m.ell((0, 0, 0), (0.6, 0.45, 1.0))
    m.ell((0, 0.3, 0.35), (0.45, 0.35, 0.5))  # hump over the shoulders
    m.ell((0, -0.15, 0.0), (0.5, 0.3, 0.75))  # belly
    m.cap((0, 0.1, -0.95), (0, -0.25, -1.35), 0.09)  # tail
    for sd in (-1, 1):
        for fz in (0.6, -0.6):
            m.ball((sd * 0.4, -0.3, fz), 0.2)  # where the legs join
    o = m.mesh()
    # Shaggy fringe: ripples hanging down the flanks.
    def shag(p):
        w = smoothstep(0.1, -0.35, p.y)
        return p + Vector((0, -0.08 * w * (0.5 + 0.5 * math.sin(p.z * 22 + p.x * 9)), 0))

    deform(o, shag)
    return o, 700, 40


def grazer_head():
    # Long-snouted head (half .225 x .2 x .35) with small swept horns.
    m = Meta(res=0.018)
    m.ell((0, 0.04, -0.08), (0.2, 0.19, 0.2))
    m.cap((0, 0.02, 0.0), (0, -0.06, 0.32), 0.12)
    m.ell((0, -0.08, 0.3), (0.1, 0.07, 0.07))  # lips
    for sd in (-1, 1):
        m.ball((sd * 0.13, 0.08, 0.06), 0.045, neg=True)  # eye pits
        m.ell((sd * 0.19, 0.14, -0.16), (0.12, 0.03, 0.05), rot_z(sd * 0.6))  # ears
    o = m.mesh()
    horns = [sweep([(sd * 0.09, 0.18, -0.1), (sd * 0.14, 0.32, -0.2), (sd * 0.16, 0.38, -0.36)], lambda u: 0.035 * (1 - u) + 0.004, 6) for sd in (-1, 1)]
    return join(o, *horns), 450, 40


def flutter_wing():
    # One paper wing, hinged at the origin and spreading to +X: a folded sheet with a crease,
    # thin but closed so it shows from both sides. The game mirrors it for the other wing.
    pts = [(0.0, 0.11), (0.08, 0.13), (0.2, 0.12), (0.33, 0.06), (0.35, -0.02), (0.24, -0.1), (0.1, -0.11), (0.0, -0.08)]
    bm = bmesh.new()
    top, bot = [], []
    for x, z in pts:
        crease = 0.03 * math.sin(x / 0.35 * math.pi)
        top.append(bm.verts.new((x, crease + 0.006, z)))
        bot.append(bm.verts.new((x, crease - 0.006, z)))
    mid_t = bm.verts.new((0.14, 0.04, 0.0))
    mid_b = bm.verts.new((0.14, 0.028, 0.0))
    n = len(pts)
    for j in range(n):
        k = (j + 1) % n
        bm.faces.new((top[j], top[k], mid_t))
        bm.faces.new((bot[k], bot[j], mid_b))
        bm.faces.new((top[k], top[j], bot[j], bot[k]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    return from_bmesh(bm), 100, 20


def crawler_body():
    # Slug foot (half .225 x .15 x .6), the head end raised a little.
    m = Meta(res=0.02)
    m.ell((0, 0, 0), (0.22, 0.14, 0.6))
    m.ell((0, 0.04, 0.42), (0.17, 0.15, 0.2))  # head
    m.ell((0, -0.08, 0), (0.27, 0.06, 0.62))  # the frilled skirt of the foot
    o = m.mesh()
    deform(o, lambda p: p + Vector((0, 0.012 * math.sin(p.z * 40) * smoothstep(-0.03, -0.09, p.y), 0)))
    return o, 450, 40


def crawler_shell():
    # A coiled shell, its coil turning round the X axis, centred near the origin and about
    # 0.8 across: whorls that shrink as they wind in, the opening facing forward and down.
    path = []
    n = 70
    turns = 2.3
    for i in range(n + 1):
        u = i / n
        a = u * turns * TAU
        k = math.exp(-0.62 * a / TAU)
        rad = 0.30 * k
        path.append(Vector((0.08 * (1 - k), math.cos(a) * rad + 0.04, math.sin(a) * rad)))
    o = sweep(path, lambda u: 0.13 * math.exp(-0.62 * u * turns) + 0.01, 14, tip=True, base=True)
    # Growth ridges across the whorls.
    me = o.data
    for i, v in enumerate(me.vertices):
        ring = i // 14
        v.co += (v.co - path[min(ring, n)]) * 0.12 * (ring % 3 == 0)
    me.update()
    return o, 1400, 45


# ---------------------------------------------------------------------------------

PARTS = {
    "LevSkull": lev_skull,
    "LevTeeth": lev_teeth,
    "LevJaw": lev_jaw,
    "LevJawTeeth": lev_jaw_teeth,
    "LevSegment": lev_segment,
    "HollowSkull": hollow_skull,
    "HollowJaw": hollow_jaw,
    "TallHead": tall_head,
    "TallRibs": tall_ribs,
    "TallPelvis": tall_pelvis,
    "PeerFace": peer_face,
    "WatchBell": watch_bell,
    "WatchMass": watch_mass,
    "KeeperRobe": keeper_robe,
    "KeeperMask": keeper_mask,
    "CartoCoat": carto_coat,
    "CartoHead": carto_head,
    "CartoHat": carto_hat,
    "LostBody": lost_body,
    "LostHead": lost_head,
    "SleeperBody": sleeper_body,
    "SleeperHead": sleeper_head,
    "FerryRobe": ferry_robe,
    "FerryHood": ferry_hood,
    "PersonRobe": person_robe,
    "PersonHead": person_head,
    "PersonHair": person_hair,
    "WispFlame": wisp_flame,
    "HopperBody": hopper_body,
    "GrazerBody": grazer_body,
    "GrazerHead": grazer_head,
    "FlutterWing": flutter_wing,
    "CrawlerBody": crawler_body,
    "CrawlerShell": crawler_shell,
}


def finish(obj, tris, sharp_deg):
    decimate(obj, tris)
    me = obj.data
    bm = bmesh.new()
    bm.from_mesh(me)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(me)
    bm.free()
    for p in me.polygons:
        p.use_smooth = True
    me.set_sharp_from_angle(angle=math.radians(sharp_deg))
    me.update()
    return obj


def write_obj(path, parts):
    lines = ["# Dreamscape models, built by tools/blender/build_models.py. Do not edit by hand.", "# Game axes: +Y up, +Z forward."]
    vbase = nbase = 1
    for name, obj in parts:
        me = obj.data
        me.calc_loop_triangles()
        cn = me.corner_normals
        lines.append(f"o {name}")
        for v in me.vertices:
            lines.append("v %.4f %.4f %.4f" % tuple(v.co))
        normals = {}
        nlist = []
        faces = []
        for tri in me.loop_triangles:
            idx = []
            for li in tri.loops:
                n = tuple(round(c, 3) for c in cn[li].vector)
                if n not in normals:
                    normals[n] = len(nlist)
                    nlist.append(n)
                idx.append((me.loops[li].vertex_index + vbase, normals[n] + nbase))
            faces.append(idx)
        for n in nlist:
            lines.append("vn %.3f %.3f %.3f" % n)
        for f in faces:
            lines.append("f " + " ".join(f"{v}//{n}" for v, n in f))
        vbase += len(me.vertices)
        nbase += len(nlist)
    with open(path, "w") as fh:
        fh.write("\n".join(lines) + "\n")


def preview(parts, out_dir):
    """Render each part on its own, three-quarter view, for a quick look."""
    os.makedirs(out_dir, exist_ok=True)
    sc = bpy.context.scene
    sc.render.engine = "CYCLES"
    sc.cycles.samples = 16
    sc.cycles.device = "CPU"
    sc.render.resolution_x = sc.render.resolution_y = 320
    sc.render.film_transparent = False
    world = bpy.data.worlds.new("w")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[0].default_value = (0.32, 0.36, 0.42, 1)
    world.node_tree.nodes["Background"].inputs[1].default_value = 0.6
    sc.world = world
    mat = bpy.data.materials.new("clay")
    mat.diffuse_color = (0.55, 0.5, 0.48, 1)
    cam = link(bpy.data.objects.new("cam", bpy.data.cameras.new("cam")))
    sun = link(bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN")))
    sun.data.energy = 3.0
    sun.rotation_euler = (math.radians(-50), math.radians(30), 0)
    sc.camera = cam
    for _, o in parts:
        o.hide_render = True
    for name, o in parts:
        o.hide_render = False
        o.rotation_euler = (math.pi / 2, 0, 0)  # game +Y up -> Blender +Z up
        o.data.materials.clear()
        o.data.materials.append(mat)
        lo = Vector([min(v.co[i] for v in o.data.vertices) for i in range(3)])
        hi = Vector([max(v.co[i] for v in o.data.vertices) for i in range(3)])
        c = (lo + hi) * 0.5
        c = Vector((c.x, -c.z, c.y))
        r = (hi - lo).length * 0.5
        # The game's +Z is forward and +Y up; look from its front-left, a little above.
        d = Vector((0.75, -1.0, 0.45)).normalized()
        cam.location = c + d * r * 2.6
        cam.rotation_euler = (c - cam.location).to_track_quat("-Z", "Y").to_euler()
        cam.data.lens = 50
        sc.render.filepath = os.path.join(out_dir, f"{name}.png")
        bpy.ops.render.render(write_still=True)
        o.hide_render = True


def main():
    ap = argparse.ArgumentParser()
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    ap.add_argument("--out", default=os.path.join(root, "dreamscape2", "assets", "models", "dreamscape.obj"))
    ap.add_argument("--only", default="")
    ap.add_argument("--preview", default="")
    ap.add_argument("--blend", default="")
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else sys.argv[1:]
    a = ap.parse_args(argv)
    reset()
    names = [n for n in PARTS if not a.only or n in a.only.split(",")]
    built = []
    for i, name in enumerate(names):
        obj, tris, sharp = PARTS[name]()
        obj.name = name
        finish(obj, tris, sharp)
        obj.location.x = 0
        built.append((name, obj))
        print(f"{name}: {len(obj.data.polygons)} tris", flush=True)
    if not a.only:
        write_obj(a.out, built)
        print("wrote", a.out)
    if a.preview:
        preview(built, a.preview)
    if a.blend:
        # Spread the parts out so the saved file is easy to look round.
        for i, (_, o) in enumerate(built):
            o.location.x = i * 40.0
        bpy.ops.wm.save_as_mainfile(filepath=os.path.abspath(a.blend))


if __name__ == "__main__":
    main()
