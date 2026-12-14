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

    def box(self, c, half, r, rot=None, neg=False, stiff=2.0):
        """A rounded box: inner half-extents `half`, softened by `r` all round."""
        e = self.mb.elements.new(type="CUBE")
        e.co = V(c)
        e.radius = r * K
        e.size_x, e.size_y, e.size_z = half
        if rot is not None:
            e.rotation = rot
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
# More helpers for the second batch: flat outlines, turning parts about.
# ---------------------------------------------------------------------------------


def slab(outline, depth, bevel_in=0.0):
    """A flat piece: `outline` [(x, y), ...] in the XY plane, thickness `depth` along Z.
    With bevel_in the faces are inset a little so the edges read rounded."""
    bm = bmesh.new()
    n = len(outline)
    cx = sum(p[0] for p in outline) / n
    cy = sum(p[1] for p in outline) / n
    def ring(z, k):
        return [bm.verts.new((cx + (x - cx) * k, cy + (y - cy) * k, z)) for x, y in outline]
    f0 = ring(depth * 0.5, 1.0)
    b0 = ring(-depth * 0.5, 1.0)
    if bevel_in:
        f1 = ring(depth * 0.5 + bevel_in, 1.0 - bevel_in * 2.0)
        b1 = ring(-depth * 0.5 - bevel_in, 1.0 - bevel_in * 2.0)
    else:
        f1, b1 = f0, b0
    cf = bm.verts.new((cx, cy, depth * 0.5 + bevel_in))
    cb = bm.verts.new((cx, cy, -depth * 0.5 - bevel_in))
    for j in range(n):
        k = (j + 1) % n
        bm.faces.new((f0[j], b0[j], b0[k], f0[k]))
        if bevel_in:
            bm.faces.new((f0[j], f0[k], f1[k], f1[j]))
            bm.faces.new((b0[k], b0[j], b1[j], b1[k]))
        bm.faces.new((f1[j], f1[k], cf))
        bm.faces.new((b1[k], b1[j], cb))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    return from_bmesh(bm)


def turned(obj, q=None, t=(0, 0, 0), s=None):
    """Turn (quaternion), scale and move every vertex of a part."""
    def f(p):
        if s is not None:
            p = Vector((p.x * s[0], p.y * s[1], p.z * s[2]))
        if q is not None:
            p = q @ p
        return p + V(t)
    return deform(obj, f)


def ring_of(n, r, y, f):
    """Call f(position, angle) for n points round a circle of radius r at height y."""
    out = []
    for k in range(n):
        a = k / n * TAU
        out.append(f(Vector((math.sin(a) * r, y, math.cos(a) * r)), a))
    return out


def tube_ring(r, thick, y=0.0, sides=6, segs=24):
    """A flat ring (torus) in the XZ plane."""
    path = [(math.sin(k / segs * TAU) * r, y, math.cos(k / segs * TAU) * r) for k in range(segs + 1)]
    return sweep(path, lambda u: thick, sides, tip=False, base=False)


# ---------------------------------------------------------------------------------
# Nightmare foes. Origin at the feet, facing +Z, one unit = one metre at scale 1.
# Storybook-creepy: big eyes, wobbly limbs, odd silhouettes, nothing grim.
# ---------------------------------------------------------------------------------


def pacer_top():
    # A spinning top with a face: a point to spin on, a fat belly, a knob on its crown,
    # a wide stitched grin and two cheek bumps either side of where the eye shines.
    prof = [(2.25, 0.0), (2.2, 0.09), (2.05, 0.1), (1.95, 0.22), (1.82, 0.5), (1.6, 0.78), (1.3, 0.92),
            (1.05, 0.95), (0.85, 0.86), (0.6, 0.6), (0.35, 0.3), (0.12, 0.08), (0.02, 0.0)]

    def shape(th, y, r, u):
        # A wobbly scalloped rim round the belly, like a hand-painted toy.
        rim = 1.0 + 0.06 * math.cos(th * 8) * smoothstep(0.75, 1.0, y) * smoothstep(1.3, 1.0, y)
        return r * rim, y, 0.0

    o = lathe(prof, 40, shape)
    remesh(o, 0.04)

    def grin(p):
        if p.z <= 0.2:
            return p
        cy = 0.95 + 0.45 * p.x * p.x  # rises at the corners
        w = smoothstep(0.09, 0.0, abs(p.y - cy)) * smoothstep(0.66, 0.5, abs(p.x))
        return p - Vector((0, 0, 0.2)) * w
    deform(o, grin)
    bumps = [Meta(res=0.03).ell((sd * 0.48, 1.22, 0.62), (0.2, 0.14, 0.14)).mesh() for sd in (-1, 1)]
    return join(o, *bumps), 700, 35


def stalker_body():
    # A gangly stick figure: knock-kneed legs, a narrow hunched chest, arms that hang to
    # its knees ending in long fingers. Neck top at y 2.25.
    m = Meta(res=0.035)
    m.ell((0, 1.95, -0.05), (0.26, 0.38, 0.17), rot_x(0.25))  # chest, hunched
    m.ell((0, 1.5, 0.0), (0.17, 0.25, 0.13))  # waist
    m.ell((0, 1.28, 0.0), (0.24, 0.12, 0.15))  # hips
    m.cap((0, 2.2, 0.05), (0, 2.38, 0.14), 0.06)  # neck
    for sd in (-1, 1):
        # Legs: thigh out, knee in, shin out to big flat feet.
        m.chain([(sd * 0.14, 1.25, 0.0), (sd * 0.07, 0.68, 0.08), (sd * 0.2, 0.08, -0.02)], 0.075, 0.05)
        m.ell((sd * 0.22, 0.04, 0.12), (0.09, 0.05, 0.2))  # feet
        # Arms: shoulder, a long droop, wrist near the knee.
        m.chain([(sd * 0.3, 2.12, -0.05), (sd * 0.42, 1.55, 0.06), (sd * 0.44, 0.92, 0.18)], 0.06, 0.04)
        for k in range(3):
            a = (k - 1) * 0.35
            m.cap((sd * 0.44, 0.9, 0.18), (sd * (0.46 + math.sin(a) * 0.08), 0.58, 0.2 + math.cos(a) * 0.05 + k * 0.03), 0.022)
    o = m.mesh()
    return o, 900, 40


def stalker_head():
    # A tall lumpy bulb with two big round eye holes and a tiny worried mouth, under a
    # floppy pointed cap that bends over. Origin at the neck.
    m = Meta(res=0.025)
    m.ell((0, 0.3, 0), (0.25, 0.34, 0.24))
    m.ell((0, 0.12, 0.08), (0.2, 0.16, 0.18))  # cheeks
    for sd in (-1, 1):
        m.ball((sd * 0.1, 0.36, 0.22), 0.085, neg=True)  # eye holes
    m.ell((0, 0.1, 0.24), (0.04, 0.025, 0.06), neg=True)  # little mouth
    o = m.mesh()
    cap_path = [(0, 0.5, -0.02), (0, 0.78, -0.04), (0.02, 1.0, -0.02), (0.1, 1.12, 0.08), (0.2, 1.1, 0.18)]
    cap = sweep(cap_path, lambda u: 0.22 * (1 - u) ** 1.2 + 0.01, 10)
    pom = Meta(res=0.02).ball((0.22, 1.08, 0.2), 0.06).mesh()
    return join(o, cap, pom), 700, 40


def mimic_body():
    # A lumpy gourd that cannot keep still, with stubby arms, a jagged grin and a lid
    # left ajar on its top (the shape it is trying to be floats above that).
    m = Meta(res=0.04)
    m.ell((0, 0.55, 0), (0.55, 0.55, 0.5))
    m.ell((0, 1.05, 0), (0.38, 0.32, 0.36))
    for k in range(5):
        a = k * 1.3
        m.ball((math.sin(a) * 0.42, 0.35 + (k % 3) * 0.25, math.cos(a) * 0.38), 0.2)  # lumps
    for sd in (-1, 1):
        m.chain([(sd * 0.5, 0.8, 0.05), (sd * 0.75, 0.62, 0.18), (sd * 0.78, 0.44, 0.3)], 0.08, 0.07)
        m.ball((sd * 0.78, 0.42, 0.32), 0.1)  # mitten hands
        m.ell((sd * 0.25, 0.04, 0.12), (0.14, 0.06, 0.18))  # feet
    # The jagged grin: a row of negative balls zigzagging across the belly.
    for k in range(9):
        x = -0.36 + k * 0.09
        m.ball((x, 0.62 + (0.04 if k % 2 else -0.03) + 0.25 * x * x, 0.5), 0.06, neg=True)
    o = m.mesh()
    lid = lathe([(1.36, 0.0), (1.33, 0.18), (1.26, 0.3), (1.22, 0.32)], 16)
    turned(lid, rot_x(-0.35), (0, 0.02, -0.06))
    return join(o, lid), 800, 40


def sentry_tower():
    # A crooked little lighthouse on root feet, leaning, with a cup at the top that holds
    # the great eye (drawn by the game at y 2.8) and round window dents up its side.
    prof = [(2.62, 0.48), (2.55, 0.52), (2.42, 0.38), (2.3, 0.22), (2.0, 0.2), (1.6, 0.26), (1.15, 0.24),
            (0.7, 0.3), (0.35, 0.36), (0.15, 0.42), (0.0, 0.45)]

    def shape(th, y, r, u):
        bulge = 1.0 + 0.1 * math.sin(y * 4.0 + th)
        stripe = 1.0 + 0.04 * (math.sin(y * TAU * 1.6) > 0.6)
        return r * bulge * stripe, y, 0.0

    o = lathe(prof, 20, shape, cap_top=False)
    # Lean: the higher, the more it bends over to one side and forward.
    deform(o, lambda p: p + Vector((0.12 * (p.y / 2.6) ** 2, 0, 0.1 * (p.y / 2.6) ** 2)))
    feet = [cone((math.sin(a) * 0.35, 0.18, math.cos(a) * 0.35), (math.sin(a) * 0.78, 0.0, math.cos(a) * 0.78), 0.12, 6)
            for a in (0.4, 1.9, 3.3, 4.8)]
    wins = []
    for k, (y, a) in enumerate([(0.75, 0.0), (1.4, 2.4), (1.9, -0.3)]):
        wins.append(Meta(res=0.02).ell((math.sin(a) * 0.29, y, math.cos(a) * 0.29), (0.07, 0.1, 0.07)).mesh())
    return join(o, *feet, *wins), 700, 40


def drifter_bell():
    # A jellyfish bell, centred: a soft dome with a frilled scalloped skirt.
    prof = [(0.5, 0.0), (0.49, 0.12), (0.44, 0.3), (0.35, 0.48), (0.2, 0.66), (0.05, 0.75), (-0.1, 0.78),
            (-0.2, 0.76), (-0.16, 0.66), (-0.05, 0.5), (0.05, 0.3), (0.1, 0.0)]

    def shape(th, y, r, u):
        if y < -0.0:
            frill = 0.08 * math.sin(th * 9) * smoothstep(0.0, -0.2, y)
            return r * (1.0 + frill * 0.6), y - abs(frill) * 0.8, 0.0
        return r * (1.0 + 0.03 * math.cos(th * 9)), y, 0.0

    return lathe(prof, 36, shape), 700, 45


def drifter_frill():
    # One frilly oral arm hanging from the origin, a wavy ribbon 1.6 long.
    path = []
    for i in range(36):
        u = i / 35
        path.append((0.1 * math.sin(u * 9.0), -u * 1.6, 0.07 * math.cos(u * 6.0)))
    o = sweep(path, lambda u: (0.08 * (1 - u) + 0.014) * (1.0 + 0.3 * math.sin(u * 40.0)), 6)
    return o, 260, 40


def jester_body():
    # A round ball of a jester: a big grinning face on its belly, a ruffled collar round
    # its middle, stubby legs in curly-toed shoes. Hat points sit on top at y ~1.7.
    m = Meta(res=0.04)
    m.ball((0, 0.98, 0), 0.72)
    m.ball((0, 1.0, 0.72), 0.11)  # round nose
    for sd in (-1, 1):
        m.ball((sd * 0.24, 1.22, 0.6), 0.13)  # goggling eyes
        m.ball((sd * 0.24, 1.24, 0.72), 0.05, neg=True)  # pupils
        m.ball((sd * 0.4, 0.92, 0.52), 0.14)  # round cheeks
        m.chain([(sd * 0.24, 0.35, 0.0), (sd * 0.3, 0.1, 0.05)], 0.09, 0.08)
    for k in range(11):
        x = -0.4 + k * 0.08
        m.ball((x, 0.74 + 0.9 * x * x, 0.68 - 0.5 * x * x), 0.06, neg=True)  # big grin
    o = m.mesh()
    def ruff(th, y, r, u):
        return r * (1.0 + 0.18 * math.cos(th * 14)), y + 0.03 * math.sin(th * 14), 0.0
    collar = lathe([(0.5, 0.0), (0.48, 0.6), (0.4, 0.82), (0.32, 0.72), (0.34, 0.0)], 56, ruff, False, False)
    shoes = [sweep([(sd * 0.3, 0.06, -0.08), (sd * 0.33, 0.06, 0.18), (sd * 0.36, 0.12, 0.32), (sd * 0.36, 0.22, 0.3)],
                   lambda u: 0.1 * (1 - u) + 0.02, 8) for sd in (-1, 1)]
    return join(o, collar, *shoes), 1000, 35


def jester_hat():
    # One floppy hat point from the origin, curling over at the end (the game hangs a bell
    # off its tip and draws three of them, tipped left, up and right).
    path = [(0, 0.0, 0), (0, 0.35, 0), (0.03, 0.65, -0.02), (0.12, 0.88, -0.02), (0.26, 0.98, 0.0), (0.38, 0.94, 0.02)]
    return sweep(path, lambda u: 0.2 * (1 - u) ** 1.1 + 0.015, 10), 260, 40


def tooth_body():
    # A big worried molar: four cusps on top, a little frown and two eye pits on its
    # front, and two roots that bend out like legs. 1.8 tall.
    m = Meta(res=0.04)
    m.ell((0, 1.25, 0), (0.62, 0.48, 0.55))
    for sx in (-1, 1):
        for sz in (-1, 1):
            m.ball((sx * 0.28, 1.62, sz * 0.24), 0.26)  # cusps
        m.chain([(sx * 0.3, 0.95, 0.0), (sx * 0.38, 0.45, 0.04), (sx * 0.5, 0.06, 0.12)], 0.22, 0.1)  # roots
        m.ball((sx * 0.2, 1.3, 0.52), 0.07, neg=True)  # eye pits
    m.cap((-0.16, 1.02, 0.55), (0.16, 1.02, 0.55), 0.035, neg=True)
    m.ball((-0.18, 1.06, 0.55), 0.04, neg=True)
    m.ball((0.18, 1.06, 0.55), 0.04, neg=True)  # the frown turns down at its corners
    o = m.mesh()
    # A crack down one side.
    deform(o, lambda p: p - Vector((0.05, 0, 0)) * smoothstep(0.035, 0.0, abs(p.x - 0.35 - 0.05 * math.sin(p.y * 9))) * (p.y > 1.0) * (p.z > 0))
    return o, 800, 40


def tooth_fang():
    # A little curved fang, root at the origin, tip up and a touch out.
    m = Meta(res=0.025)
    m.chain([(0, 0.0, 0), (0, 0.25, 0.02), (0.02, 0.48, 0.08), (0.04, 0.62, 0.16)], 0.13, 0.03)
    return m.mesh(), 160, 40


def weeper_body():
    # A drooping cloaked figure, all hanging folds and sleeves too long for it, 0..1.75.
    prof = [(1.75, 0.0), (1.72, 0.2), (1.6, 0.32), (1.35, 0.36), (1.0, 0.44), (0.5, 0.6), (0.15, 0.74), (0.0, 0.78)]
    body = lathe(prof, 24, robe_shape(9, 0.1, 0.12, 2.0))
    deform(body, lambda p: p + Vector((0, 0, 0.12 * smoothstep(0.6, 1.7, p.y))))  # stoops forward
    sleeves = []
    for sd in (-1, 1):
        sleeves.append(sweep([(sd * 0.32, 1.55, 0.1), (sd * 0.48, 1.25, 0.32), (sd * 0.42, 0.75, 0.46), (sd * 0.36, 0.28, 0.42)],
                             lambda u: 0.1 + 0.12 * u, 8))
    return join(body, *sleeves), 800, 35


def weeper_head():
    # A soft hooded head, centred, with sad sockets sloping down at the outside and a
    # small round open mouth.
    m = Meta(res=0.025)
    m.ell((0, 0, 0), (0.36, 0.42, 0.36))
    m.ell((0, 0.12, -0.1), (0.42, 0.4, 0.38))  # hood
    m.ell((0, -0.02, 0.32), (0.26, 0.3, 0.12), neg=True)  # face hollow inside the hood
    for sd in (-1, 1):
        m.ell((sd * 0.12, 0.06, 0.25), (0.08, 0.035, 0.08), rot_z(sd * 0.45), neg=True)
    m.ball((0, -0.16, 0.26), 0.05, neg=True)
    return m.mesh(), 500, 40


def lullaby_box():
    # A music box that walks: a bowed box on curly feet, a lid that bulges, a face on its
    # front that sings an "o", and a socket on its back for the key.
    bm_box = Meta(res=0.05)
    bm_box.box((0, 1.45, 0), (0.72, 0.85, 0.52), 0.25)
    bm_box.box((0, 2.55, 0), (0.8, 0.08, 0.6), 0.18)  # lid
    for sd in (-1, 1):
        bm_box.ball((sd * 0.38, 1.85, 0.75), 0.2, neg=True)  # eyes
    bm_box.ell((0, 1.25, 0.78), (0.16, 0.22, 0.15), neg=True)  # singing mouth
    o = bm_box.mesh()
    # Bowed sides, like old furniture.
    deform(o, lambda p: Vector((p.x * (1.0 + 0.1 * math.sin(min(max(p.y - 0.4, 0), 2.1) / 2.1 * math.pi)), p.y, p.z)))
    feet = []
    for sx in (-1, 1):
        for sz in (-1, 1):
            path = [(sx * 0.6, 0.62, sz * 0.4), (sx * 0.75, 0.25, sz * 0.55), (sx * 0.95, 0.05, sz * 0.6), (sx * 1.05, 0.15, sz * 0.55)]
            feet.append(sweep(path, lambda u: 0.13 * (1 - u) + 0.04, 8))
    return join(o, *feet), 1100, 40


def lullaby_key():
    # A wind-up key with a two-lobed bow, its shaft along -Z from the origin.
    shaft = sweep([(0, 0, 0), (0, 0, -0.5)], lambda u: 0.07, 8)
    lobes = []
    for sd in (-1, 1):
        r = tube_ring(0.25, 0.07, 0, 8, 20)
        turned(r, None, (sd * 0.3, 0, -0.62))
        lobes.append(r)
    return join(shaft, *lobes), 400, 40


def moth_body():
    # A fuzzy moth body along +Z, centred: big eyes, a fluffy collar, feathered antennae.
    m = Meta(res=0.018)
    m.ell((0, 0, -0.08), (0.13, 0.12, 0.32))
    m.ball((0, 0.02, 0.24), 0.12)  # fluffy collar
    m.ball((0, 0.02, 0.36), 0.09)  # head
    for sd in (-1, 1):
        m.ball((sd * 0.07, 0.04, 0.42), 0.05)  # eyes
    o = m.mesh()
    lumps(o, 0.012, 12.0, 4.0)
    ants = []
    for sd in (-1, 1):
        base = Vector((sd * 0.04, 0.08, 0.42))
        path = [base, base + Vector((sd * 0.06, 0.12, 0.08)), base + Vector((sd * 0.14, 0.18, 0.12))]
        ants.append(sweep(path, lambda u: 0.012, 5))
        for k in range(4):
            u = 0.3 + k * 0.18
            p = base.lerp(path[2], u)
            ants.append(cone(p, p + Vector((sd * 0.05, 0.03, 0.03)), 0.012, 4))
    return join(o, *ants), 450, 40


def moth_wing():
    # One wing, hinged at the origin and spreading to +X: a broad rounded forewing with a
    # scalloped trailing edge and a raised eyespot. The game mirrors it.
    pts = []
    for i in range(18):
        a = i / 17 * math.pi
        x = 0.62 * math.sin(a)
        z = 0.32 * math.cos(a) - 0.04
        if a > math.pi * 0.5:
            x *= 1.0 + 0.06 * math.sin(a * 8)
        pts.append((x, z))
    o = slab(pts, 0.025)
    turned(o, rot_x(math.pi / 2))  # outline was in XY: lay it flat in XZ
    spot = tube_ring(0.07, 0.022, 0.02, 5, 14)
    turned(spot, None, (0.36, 0.0, -0.02))
    dot = Meta(res=0.012).ell((0.36, 0.01, -0.02), (0.035, 0.02, 0.035)).mesh()
    return join(o, spot, dot), 220, 25


def mask_face():
    # A theatre mask, centred, facing +Z: a curved shell, almond eyes that tip up, a lopsided
    # grin, curls on the cheeks and a ribbon behind.
    m = Meta(res=0.03)
    m.ell((0, 0, 0), (0.6, 0.75, 0.3))
    m.ell((0, 0, -0.12), (0.52, 0.68, 0.28), neg=True)  # hollow behind
    for sd in (-1, 1):
        m.ell((sd * 0.22, 0.18, 0.24), (0.14, 0.06, 0.15), rot_z(sd * -0.35), neg=True)
    for k in range(8):
        x = -0.28 + k * 0.08
        m.ball((x, -0.3 + 0.9 * x * x + 0.06 * x, 0.25), 0.055, neg=True)  # grin, higher on one side
    o = m.mesh()
    curls = []
    for sd in (-1, 1):
        path = []
        for i in range(16):
            a = i / 15 * TAU * 1.2
            r = 0.1 * (1 - i / 18)
            path.append((sd * (0.38 + math.cos(a) * r), -0.08 + math.sin(a) * r, 0.24 - 0.03 * abs(math.cos(a))))
        curls.append(sweep(path, lambda u: 0.022 * (1 - u * 0.6), 5))
    ribbon = [sweep([(sd * 0.55, 0.15, -0.05), (sd * 0.7, 0.05, -0.2), (sd * 0.66, -0.25, -0.3)], lambda u: 0.03, 5) for sd in (-1, 1)]
    return join(o, *curls, *ribbon), 900, 35


def mask_cloak():
    # The cloak the mask hangs over: a narrow draped body with hanging sleeves and a
    # high collar, 0..1.9.
    prof = [(1.9, 0.0), (1.88, 0.26), (1.7, 0.36), (1.5, 0.34), (1.0, 0.36), (0.4, 0.52), (0.0, 0.66)]
    body = lathe(prof, 24, robe_shape(8, 0.09, 0.15, 3.0))
    collar = lathe([(2.05, 0.42), (1.85, 0.34), (1.75, 0.3)], 24, lambda th, y, r, u: (r * (1.0 + 0.2 * math.cos(th * 6)) * (1.0 - 0.6 * (math.cos(th) > 0.6)), y, 0.0), False, False)
    sleeves = [sweep([(sd * 0.35, 1.7, 0.0), (sd * 0.6, 1.3, 0.1), (sd * 0.62, 0.8, 0.2)], lambda u: 0.08 + 0.16 * u, 8) for sd in (-1, 1)]
    return join(body, collar, *sleeves), 800, 35


def leech_body():
    # A ringed leech, its round sucker mouth at the origin end (+Z) ringed with little teeth,
    # the body trailing back along -Z, sagging between the rings.
    path = []
    for i in range(24):
        u = i / 23
        path.append((0.0, 0.32 + 0.04 * math.sin(u * 9), 0.28 - u * 1.5))
    o = sweep(path, lambda u: 0.3 * (0.75 + 0.35 * math.sin(min(u * 1.6, 1.0) * math.pi * 0.8)) * (1.0 - 0.5 * u) * (1 + 0.08 * math.cos(u * 60)), 12)
    deform(o, lambda p: Vector((p.x, 0.32 + (p.y - 0.32) * 0.7, p.z)))  # flatter than round
    teeth = ring_of(8, 0.17, 0.32, lambda p, a: cone(p + Vector((0, 0, 0.26)), p * 0.6 + Vector((0, 0.13, 0.36)), 0.04, 4))
    lip = tube_ring(0.18, 0.05, 0, 6, 16)
    turned(lip, rot_x(math.pi / 2), (0, 0.32, 0.28))
    return join(o, lip, *teeth), 700, 40


# ---------------------------------------------------------------------------------
# Props. They tilt and lean the way furniture does in dreams.
# ---------------------------------------------------------------------------------


def column_drum():
    # One drum of a fluted column, unit size like Mesh::Cylinder (radius 0.5, y -0.5..0.5),
    # chipped at its rims and a little barrel-bellied.
    prof = [(0.5, 0.0), (0.5, 0.42), (0.46, 0.47), (0.3, 0.49), (0.0, 0.5), (-0.3, 0.49), (-0.46, 0.47), (-0.5, 0.42), (-0.5, 0.0)]

    def shape(th, y, r, u):
        flute = 1.0 - 0.1 * max(0.0, math.cos(th * 12)) ** 2 * smoothstep(0.47, 0.4, abs(y))
        chip = 1.0 - 0.12 * max(0.0, noise.noise(Vector((math.cos(th) * 2.0, math.sin(th) * 2.0, y * 3.0)))) * smoothstep(0.38, 0.5, abs(y))
        return r * flute * chip, y, 0.0

    return lathe(prof, 48, shape), 600, 35


def column_cap():
    # A capital, unit size like a drum: an abacus slab on top and scrolled volutes curling
    # down either side.
    prof = [(0.5, 0.0), (0.5, 0.6), (0.38, 0.62), (0.3, 0.55), (0.1, 0.48), (-0.5, 0.44), (-0.5, 0.0)]
    body = lathe(prof, 24, lambda th, y, r, u: (r * (1.0 + 0.25 * max(0.0, abs(math.sin(th)) - 0.7) * (y > 0.3)), y, 0.0))
    vol = []
    for sd in (-1, 1):
        path = []
        for i in range(22):
            a = i / 21 * TAU * 1.4
            r = 0.2 * (1 - i / 26)
            path.append((sd * (0.52 + math.sin(a) * r * 0.6), 0.2 - math.cos(a) * r + 0.2 * (1 - i / 21), 0.0))
        v = sweep(path, lambda u: 0.07 * (1 - u * 0.6), 6)
        vol.append(v)
        v2 = sweep([(x, y, z + 0.0) for x, y, z in path], lambda u: 0.07 * (1 - u * 0.6), 6)
        turned(v2, rot_y(math.pi / 2))
        vol.append(v2)
    return join(body, *vol), 900, 35


def stair_slab():
    # A floating step, unit box (x -0.5..0.5 wide, z -0.5..0.5 deep): a warped tread on top
    # (y 0.15..0.5) with a scrolled bracket curling underneath like a fern frond.
    prof = []
    o = slab([(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)], 0.35)
    turned(o, rot_x(math.pi / 2), (0, 0.32, 0))
    remesh(o, 0.06)
    deform(o, lambda p: p + Vector((0, 0.05 * math.sin(p.x * 3.0 + p.z * 2.0), 0)))  # warped tread
    path = []
    for i in range(24):
        a = i / 23 * TAU * 1.3
        r = 0.28 * (1 - i / 28)
        path.append((0.25 - i / 23 * 0.5 * 0.0, 0.1 - r + r * math.cos(a) - 0.15 * (i / 23), -0.1 + r * math.sin(a)))
    frond = sweep(path, lambda u: 0.06 * (1 - u * 0.7), 6)
    turned(frond, rot_y(math.pi / 2), (0, 0, 0))
    return join(o, frond), 500, 30


def bloom_petal():
    # One petal, root at the origin, reaching along +Z one unit: spoon-cupped, curling up at
    # the tip, with a crease down its middle.
    rows = []
    n, w = 14, 9
    for i in range(n):
        u = i / (n - 1)
        half = 0.42 * math.sin(math.pi * min(1.0, 0.15 + u * 0.95)) ** 0.8 + 0.02
        z = u
        lift = 0.35 * u ** 2.5
        row = []
        for j in range(w):
            s = j / (w - 1) * 2 - 1
            x = s * half
            y = lift + 0.12 * s * s * (0.3 + u) - 0.03 * (1 - abs(s))
            row.append(Vector((x, y, z)))
        rows.append(row)
    bm = bmesh.new()
    top = [[bm.verts.new(p + Vector((0, 0.012, 0))) for p in r] for r in rows]
    bot = [[bm.verts.new(p - Vector((0, 0.012, 0))) for p in r] for r in rows]
    for i in range(n - 1):
        for j in range(w - 1):
            bm.faces.new((top[i][j], top[i][j + 1], top[i + 1][j + 1], top[i + 1][j]))
            bm.faces.new((bot[i][j], bot[i + 1][j], bot[i + 1][j + 1], bot[i][j + 1]))
    for i in range(n - 1):
        for j in (0, w - 1):
            bm.faces.new((top[i][j], top[i + 1][j], bot[i + 1][j], bot[i][j]))
    for j in range(w - 1):
        bm.faces.new((top[-1][j], bot[-1][j], bot[-1][j + 1], top[-1][j + 1]))
        bm.faces.new((top[0][j], top[0][j + 1], bot[0][j + 1], bot[0][j]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    return from_bmesh(bm), 260, 30


def bloom_heart():
    # The heart of the bloom, centred: a fuzzy button with stamens on wobbly stalks.
    m = Meta(res=0.03)
    m.ell((0, 0, 0), (0.32, 0.2, 0.32))
    for k in range(9):
        a = k * 2.4
        r = 0.18
        tip = Vector((math.sin(a) * (r + 0.12), 0.45 + 0.08 * math.sin(k * 1.7), math.cos(a) * (r + 0.12)))
        m.cap((math.sin(a) * r * 0.6, 0.15, math.cos(a) * r * 0.6), tip, 0.025)
        m.ball(tip, 0.06)
    o = m.mesh()
    lumps(o, 0.01, 8.0, 6.0)
    return o, 500, 40


def totem_head():
    # A carved totem block, unit box: a round-eyed face poking its tongue out, ears like
    # handles. Stacks with TotemWing.
    m = Meta(res=0.04)
    m.ell((0, 0, 0), (0.42, 0.48, 0.42))
    for sd in (-1, 1):
        m.ball((sd * 0.17, 0.12, 0.4), 0.12, neg=True)  # big round eyes
        m.ball((sd * 0.17, 0.12, 0.32), 0.05)  # pupils
        m.ell((sd * 0.46, 0.05, 0.0), (0.08, 0.2, 0.12))  # ears
    m.ell((0, -0.2, 0.42), (0.16, 0.06, 0.08), neg=True)  # mouth
    m.ell((0, -0.26, 0.42), (0.07, 0.1, 0.05))  # tongue
    m.ell((0, 0.0, 0.43), (0.05, 0.07, 0.06))  # nose
    o = m.mesh()
    def boxy(p):
        d = p.copy()
        k = 1.0 + 0.22 * (abs(d.x) * abs(d.z)) / max(Vector((d.x, 0, d.z)).length, 0.1)
        return Vector((d.x * k, d.y, d.z * k))
    deform(o, boxy)
    return o, 700, 35


def totem_wing():
    # A totem block with a hooked beak and spread wings, unit size (wings reach x 0.9).
    m = Meta(res=0.04)
    m.ell((0, 0, 0), (0.36, 0.42, 0.36))
    for sd in (-1, 1):
        m.ball((sd * 0.15, 0.15, 0.33), 0.07, neg=True)
    m.cap((0, 0.05, 0.3), (0, -0.12, 0.55), 0.09)  # beak
    m.ball((0, -0.16, 0.54), 0.05)
    o = m.mesh()
    wings = []
    for sd in (-1, 1):
        pts = [(0.25, 0.25), (0.6, 0.38), (0.9, 0.3), (0.85, 0.15), (0.72, 0.12), (0.78, 0.0), (0.62, -0.04), (0.66, -0.16), (0.3, -0.12)]
        w = slab([(sd * x, y) for x, y in pts], 0.12, 0.03)
        turned(w, None, (0, 0, -0.05))
        wings.append(w)
    return join(o, *wings), 600, 35


def door_frame():
    # A crooked door frame: posts leaning apart, a sagging lintel with a little peaked
    # pediment, and a doorstep. Origin at the bottom centre; 1.9 wide, 3.0 high.
    def post(x0, x1):
        return sweep([(x0, 0.0, 0), (x0 * 0.5 + x1 * 0.5 + 0.03, 1.4, 0), (x1, 2.75, 0)], lambda u: 0.1, 4)
    left = post(-0.85, -0.78)
    right = post(0.85, 0.95)
    lintel = sweep([(-0.98, 2.78, 0), (-0.3, 2.68, 0), (0.4, 2.72, 0), (1.06, 2.86, 0)], lambda u: 0.11, 4)
    ped = slab([(-0.7, 2.85), (0.15, 3.15), (0.95, 2.95)], 0.16)
    step = slab([(-1.0, 0.0), (1.05, 0.0), (1.0, 0.12), (-0.95, 0.12)], 0.5)
    o = join(left, right, lintel, ped, step)
    deform(o, lambda p: p + Vector((0, 0, 0.04 * math.sin(p.y * 2.0))))
    return o, 400, 30


def door_leaf():
    # The door, hinged at the origin (its left edge), 1.45 wide and 2.55 high: panels, a big
    # round knob and a keyhole, its top corner bent like a page.
    o = slab([(0.0, 0.0), (1.45, 0.0), (1.47, 2.4), (1.3, 2.58), (0.02, 2.55)], 0.08)
    turned(o, None, (0, 0, 0))
    panels = []
    for (x0, y0, x1, y1) in [(0.2, 0.25, 1.25, 1.15), (0.2, 1.4, 1.25, 2.3)]:
        p = slab([(x0, y0), (x1, y0), (x1, y1), (x0, y1)], 0.03)
        turned(p, None, (0, 0, 0.05))
        panels.append(p)
    knob = Meta(res=0.02).ball((1.25, 1.25, 0.1), 0.09).ball((1.25, 1.25, -0.1), 0.09).mesh()
    hole = Meta(res=0.015).ell((1.25, 1.08, 0.06), (0.03, 0.06, 0.02)).mesh()
    return join(o, *panels, knob, hole), 300, 30


def chair():
    # A dream chair: spindly legs far too long and bending, a little round seat, a tall
    # leaning back with a curl at its top. Origin at the feet; seat at 0.95.
    seat = lathe([(1.0, 0.0), (1.0, 0.3), (0.96, 0.34), (0.9, 0.3), (0.9, 0.0)], 16)
    legs = []
    for k, (x, z) in enumerate([(-0.22, -0.2), (0.22, -0.2), (-0.22, 0.2), (0.22, 0.2)]):
        bendy = 0.08 * (1 if k % 2 else -1)
        legs.append(sweep([(x, 0.92, z), (x * 1.2 + bendy, 0.5, z * 1.3), (x * 1.5, 0.0, z * 1.5)], lambda u: 0.035 - 0.012 * u, 5))
    back = []
    for sd in (-1, 1):
        back.append(sweep([(sd * 0.2, 0.98, -0.22), (sd * 0.22, 1.5, -0.3), (sd * 0.17, 2.0, -0.36)], lambda u: 0.035, 5))
    curl = []
    for i in range(18):
        a = i / 17 * TAU * 1.1
        r = 0.14 * (1 - i / 22)
        curl.append((-0.22 + i / 17 * 0.44, 2.0 + r * math.sin(a) + 0.04, -0.36 - r * math.cos(a) * 0.3))
    top = sweep(curl, lambda u: 0.04, 5)
    rails = [sweep([(-0.2, y, -0.22 - (y - 1) * 0.12), (0.2, y, -0.22 - (y - 1) * 0.12)], lambda u: 0.022, 4) for y in (1.3, 1.6)]
    return join(seat, *legs, *back, top, *rails), 600, 35


def lamp():
    # A floor lamp whose stem is an S that has gone soft, on a round foot; the shade hangs
    # from its top (see LampShade) at (0.35, 2.75, 0).
    foot = lathe([(0.12, 0.0), (0.1, 0.22), (0.04, 0.3), (0.0, 0.32)], 16)
    path = [(0, 0.1, 0), (0.08, 0.7, 0), (-0.08, 1.4, 0.02), (0.05, 2.1, 0.0), (0.22, 2.7, 0.0), (0.35, 2.85, 0.0), (0.42, 2.78, 0.0)]
    stem = sweep(path, lambda u: 0.035, 6)
    knot = Meta(res=0.02).ball((-0.06, 1.35, 0.02), 0.06).mesh()
    return join(foot, stem, knot), 300, 35


def lamp_shade():
    # A drooping shade with a tasselled fringe, hung from the origin, 0.5 tall.
    def shape(th, y, r, u):
        sag = -0.06 * (0.5 + 0.5 * math.sin(th * 2 + 0.6))
        tassel = -0.05 * max(0.0, math.cos(th * 10)) ** 6 if u > 0.8 else 0.0
        return r * (1.0 + 0.05 * math.cos(th * 10) * u), y + sag * u + tassel, 0.0
    prof = [(0.0, 0.05), (-0.04, 0.14), (-0.2, 0.26), (-0.42, 0.38), (-0.5, 0.42), (-0.46, 0.38), (-0.28, 0.24), (-0.08, 0.1)]
    return lathe(prof, 30, shape, True, False), 500, 40


def clock_face():
    # A soft clock, face towards +Z, radius 1: a thick rim and dial whose bottom has begun
    # to melt and drip, with bumps where the hours are.
    o = Meta(res=0.03)
    o.ell((0, 0, 0), (1.0, 1.0, 0.1))
    for k in range(12):
        a = k / 12 * TAU
        o.ball((math.sin(a) * 0.82, math.cos(a) * 0.82, 0.08), 0.06 if k % 3 else 0.09)
    me = o.mesh()
    rim = tube_ring(1.0, 0.08, 0, 8, 40)
    turned(rim, rot_x(math.pi / 2))
    me = join(me, rim)

    def melt(p):
        drip = smoothstep(-0.2, -1.0, p.y)
        long = 0.6 * drip * (0.6 + 0.4 * math.sin(p.x * 5.0 + 1.0)) * smoothstep(0.9, 0.2, abs(p.x))
        return Vector((p.x * (1.0 - 0.15 * drip), p.y - long, p.z + 0.2 * drip * drip))
    deform(me, melt)
    return me, 900, 35


# ---------------------------------------------------------------------------------
# The leviathan's extras (head units `hs`): fins and a lure, so it reads head-on.
# ---------------------------------------------------------------------------------


def lev_fin():
    # A pectoral fin, root at the origin, sweeping out along +X and back along -Z: webbed
    # between bony rays, its trailing edge scalloped. The game mirrors it.
    pts = [(0.0, 1.0), (2.5, 1.6), (5.0, 1.0), (7.5, -1.0), (8.2, -3.2), (7.0, -3.6), (6.2, -2.6), (5.2, -3.8), (4.2, -2.8),
           (3.2, -3.9), (2.2, -2.7), (1.0, -2.6), (0.0, -1.4)]
    o = slab([(x, z) for x, z in pts], 0.35)
    turned(o, rot_x(math.pi / 2))
    remesh(o, 0.3)
    deform(o, lambda p: p + Vector((0, 0.25 * math.sin(p.x * 0.9) + 0.06 * p.x, 0)))
    rays = []
    for k, tip in enumerate([(7.6, -1.0), (7.6, -3.4), (5.4, -3.6), (3.4, -3.7), (1.3, -2.5)]):
        rays.append(sweep([(0.2, 0.25, 0), (tip[0] * 0.5, 0.35 + 0.25 * math.sin(tip[0] * 0.45), tip[1] * 0.5), (tip[0], 0.25 * math.sin(tip[0] * 0.9) + 0.06 * tip[0] + 0.15, tip[1])],
                          lambda u: 0.32 * (1 - u) + 0.08, 5))
    return join(o, *rays), 600, 35


def lev_lure():
    # A lure on a long stalk rising from its brow and arching out over the snout, like a
    # deep-sea angler's. Origin at the root; the bulb the game lights sits at (0, 7.2, 11.5).
    path = []
    for i in range(16):
        u = i / 15
        a = u * math.pi * 0.85
        path.append((0.3 * math.sin(u * 6), 0.4 + 6.8 * math.sin(a) + 0.5 * u, 11.5 * (1 - math.cos(a * 0.9)) / (1 - math.cos(math.pi * 0.85 * 0.9))))
    stalk = sweep(path, lambda u: 0.45 * (1 - u) + 0.12, 6)
    cup = lathe([(0.0, 0.0), (-0.3, 0.55), (-0.9, 0.8), (-1.0, 0.7), (-0.4, 0.3)], 10, None, True, False)
    turned(cup, None, (path[-1][0], path[-1][1] + 0.4, path[-1][2]))
    return join(stalk, cup), 300, 35


# ---------------------------------------------------------------------------------
# Hidden effects you can wear: what lies waiting, and what you see of it once worn.
# ---------------------------------------------------------------------------------


def fx_umbrella():
    # An open umbrella, the shaft along Y from the hook (y 0) to the tip (y 1.2): a scalloped
    # eight-panel canopy with a curly handle. Worn, it hangs over your head.
    def shape(th, y, r, u):
        panel = (0.5 + 0.5 * math.cos(th * 8)) ** 0.5
        return r * (0.92 + 0.08 * panel), y - 0.06 * (1 - panel) * u, 0.0
    canopy = lathe([(1.2, 0.0), (1.15, 0.25), (1.02, 0.5), (0.86, 0.68), (0.76, 0.74), (0.8, 0.6), (0.92, 0.46), (1.08, 0.22)], 48, shape, True, False)
    shaft = sweep([(0, 1.25, 0), (0, 0.15, 0)], lambda u: 0.02, 5, tip=False)
    hook = []
    for i in range(12):
        a = i / 11 * math.pi * 1.1
        hook.append((0.0, 0.15 - 0.09 * math.sin(a), 0.09 - 0.09 * math.cos(a)))
    handle = sweep(hook, lambda u: 0.028, 6)
    return join(canopy, shaft, handle), 600, 35


def fx_lantern():
    # A little hand lantern, origin at its base, 0.55 tall: a cap with a ring to carry it by,
    # a caged glass belly and a round foot.
    body = lathe([(0.55, 0.0), (0.5, 0.06), (0.46, 0.14), (0.42, 0.12), (0.4, 0.1), (0.35, 0.13), (0.25, 0.15), (0.12, 0.12),
                  (0.08, 0.1), (0.06, 0.13), (0.0, 0.13)], 12)
    bars = ring_of(6, 0.13, 0.0, lambda p, a: sweep([p + Vector((0, 0.07, 0)), p * 1.12 + Vector((0, 0.24, 0)), p + Vector((0, 0.4, 0))], lambda u: 0.01, 4))
    ring = tube_ring(0.07, 0.012, 0, 5, 14)
    turned(ring, rot_z(math.pi / 2), (0, 0.63, 0))
    return join(body, ring, *bars), 400, 35


def fx_bicycle():
    # A penny-farthing, side-on along Z: a great front wheel, a tiny back one, a curving
    # spine, a saddle and handlebars that curl. Origin on the ground under the big wheel.
    parts = []
    for c, r in [((0, 0.65, 0.25), 0.65), ((0, 0.18, -0.85), 0.18)]:
        t = tube_ring(r, 0.03, 0, 5, 32)
        turned(t, rot_z(math.pi / 2), c)
        parts.append(t)
        for k in range(8 if r > 0.3 else 5):
            a = k / (8 if r > 0.3 else 5) * math.pi
            d = Vector((0, math.cos(a), math.sin(a))) * r
            parts.append(sweep([Vector(c) - d, Vector(c) + d], lambda u: 0.008, 3))
    spine = sweep([(0, 1.32, 0.12), (0, 1.38, -0.1), (0, 1.1, -0.5), (0, 0.6, -0.75), (0, 0.2, -0.85)], lambda u: 0.035, 6)
    fork = sweep([(0, 1.36, 0.18), (0, 0.65, 0.25)], lambda u: 0.03, 5)
    saddle = Meta(res=0.03).ell((0, 1.45, -0.08), (0.1, 0.05, 0.16)).mesh()
    bars = sweep([(-0.32, 1.52, 0.2), (-0.22, 1.42, 0.2), (0, 1.4, 0.2), (0.22, 1.42, 0.2), (0.32, 1.52, 0.2), (0.34, 1.58, 0.14)], lambda u: 0.02, 5)
    return join(*parts, spine, fork, saddle, bars), 900, 40


def fx_cat():
    # A cat mask with tall ears and whiskers, centred, facing +Z.
    m = Meta(res=0.02)
    m.ell((0, 0, 0), (0.24, 0.2, 0.12))
    m.ell((0, -0.02, -0.06), (0.21, 0.17, 0.1), neg=True)
    for sd in (-1, 1):
        m.ell((sd * 0.09, 0.03, 0.1), (0.05, 0.025, 0.04), rot_z(sd * -0.3), neg=True)
    m.ball((0, -0.06, 0.12), 0.03)
    o = m.mesh()
    ears = [cone((sd * 0.13, 0.12, 0.0), (sd * 0.2, 0.36, -0.01), 0.09, 4) for sd in (-1, 1)]
    wh = []
    for sd in (-1, 1):
        for k in range(3):
            wh.append(sweep([(sd * 0.12, -0.07 + k * 0.025, 0.11), (sd * 0.36, -0.1 + k * 0.05, 0.08)], lambda u: 0.004, 3))
    return join(o, *ears, *wh), 400, 35


def fx_mushroom():
    # A little spotted mushroom with a bite out of its cap (eat it and you shrink).
    m = Meta(res=0.02)
    m.cap((0, 0.0, 0), (0, 0.3, 0), 0.08)
    m.ell((0, 0.36, 0), (0.28, 0.16, 0.28))
    m.ell((0, 0.28, 0), (0.24, 0.06, 0.24), neg=True)
    m.ball((0.3, 0.45, 0.14), 0.09, neg=True)  # the bite
    for k in range(6):
        a = k * 1.1
        m.ball((math.sin(a) * 0.17, 0.48 - 0.02 * (k % 2), math.cos(a) * 0.17), 0.035)
    return m.mesh(), 400, 40


def fx_frog():
    # A frog sitting, origin under it, facing +Z: bulgy eyes, a wide mouth, folded legs.
    m = Meta(res=0.02)
    m.ell((0, 0.18, 0), (0.22, 0.16, 0.24), rot_x(-0.35))
    for sd in (-1, 1):
        m.ball((sd * 0.1, 0.35, 0.12), 0.08)  # eye bulges
        m.ball((sd * 0.12, 0.37, 0.19), 0.03, neg=True)  # pupils
        m.ell((sd * 0.2, 0.09, -0.05), (0.11, 0.09, 0.16))  # haunches
        m.ell((sd * 0.13, 0.04, 0.17), (0.07, 0.04, 0.08))  # front feet
    o = m.mesh()
    deform(o, lambda p: p - Vector((0, 0, 0.02)) * smoothstep(0.012, 0.0, abs(p.y - 0.17 - 0.3 * p.x * p.x)) * (p.z > 0.12))
    return o, 450, 40


# ---------------------------------------------------------------------------------
# The Gray Man.
# ---------------------------------------------------------------------------------


def gray_coat():
    # A long coat that flares, shoulders a little too high, arms hanging straight with
    # long hands. Origin at the feet; collar at 2.45.
    prof = [(2.48, 0.0), (2.46, 0.16), (2.38, 0.42), (2.25, 0.44), (1.8, 0.34), (1.2, 0.36), (0.6, 0.44), (0.12, 0.52), (0.08, 0.5), (0.08, 0.0)]
    body = lathe(prof, 24, robe_shape(5, 0.04, 0.0, 4.0))
    deform(body, lambda p: Vector((p.x, p.y, p.z * 0.75)))
    arms = []
    for sd in (-1, 1):
        arms.append(sweep([(sd * 0.48, 2.3, 0.0), (sd * 0.52, 1.6, 0.02), (sd * 0.52, 0.9, 0.04)], lambda u: 0.11 - 0.03 * u, 7))
        arms.append(Meta(res=0.025).ell((sd * 0.52, 0.78, 0.05), (0.05, 0.16, 0.08)).mesh())
    legs = [sweep([(sd * 0.14, 0.1, 0), (sd * 0.14, 0.5, 0)], lambda u: 0.07, 6) for sd in (-1, 1)]
    return join(body, *arms, *legs), 700, 35


def gray_head():
    # A smooth faceless egg on a long neck, origin at the collar.
    m = Meta(res=0.02)
    m.cap((0, -0.05, 0), (0, 0.18, 0), 0.07)
    m.ell((0, 0.38, 0.02), (0.18, 0.25, 0.19))
    return m.mesh(), 300, 40


def gray_hat():
    # A hat a little too tall, its crown leaning, the brim curling. Origin under the brim.
    brim = lathe([(0.03, 0.0), (0.0, 0.42), (-0.03, 0.43), (-0.02, 0.38), (0.01, 0.0)], 24,
                 lambda th, y, r, u: (r, y + 0.04 * math.cos(th * 2) * smoothstep(0.3, 0.43, r), 0.0))
    crown = lathe([(0.62, 0.0), (0.6, 0.21), (0.4, 0.22), (0.12, 0.23), (0.1, 0.25), (0.0, 0.25)], 20)
    deform(crown, lambda p: p + Vector((0.08 * (p.y / 0.62) ** 2, 0, 0)))
    return join(brim, crown), 300, 35


# ---------------------------------------------------------------------------------
# Rare sightings.
# ---------------------------------------------------------------------------------


def whale_body():
    # A sky whale, centred, nose to +Z, two units long: a round head, grooved belly, long
    # pectoral fins, and a tiny house with a tree on its back.
    m = Meta(res=0.035)
    m.ell((0, 0, 0.15), (0.36, 0.32, 0.85))
    m.ell((0, -0.05, 0.6), (0.34, 0.3, 0.38))  # big head
    m.cap((0, 0, -0.5), (0, 0.05, -1.0), 0.14)  # tail stock
    m.ell((0, 0.08, 0.95), (0.04, 0.03, 0.06), neg=True)  # blowhole
    for sd in (-1, 1):
        m.ball((sd * 0.3, -0.02, 0.78), 0.04, neg=True)  # small eyes
    o = m.mesh()
    deform(o, lambda p: p - Vector((0, 0.012, 0)) * (math.sin(p.x * 60) > 0.3) * smoothstep(-0.15, -0.28, p.y))  # belly grooves
    fins = []
    for sd in (-1, 1):
        pts = [(0.0, 0.08), (0.25, 0.0), (0.45, -0.16), (0.42, -0.22), (0.18, -0.12), (0.0, -0.08)]
        f = slab([(x, z) for x, z in pts], 0.035)
        turned(f, rot_x(math.pi / 2), (0, 0, 0))
        if sd < 0:
            deform(f, lambda p: Vector((-p.x, p.y, p.z)))
        turned(f, rot_z(sd * -0.4), (sd * 0.28, -0.18, 0.5))
        fins.append(f)
    house = slab([(-0.13, 0.0), (0.13, 0.0), (0.13, 0.16), (0.0, 0.28), (-0.13, 0.16)], 0.2)
    turned(house, rot_y(0.4), (0.0, 0.27, 0.2))
    chim = slab([(0.05, 0.18), (0.1, 0.18), (0.1, 0.32), (0.05, 0.32)], 0.05)
    turned(chim, rot_y(0.4), (0.0, 0.27, 0.2))
    tree = Meta(res=0.02).cap((0.08, 0.28, -0.12), (0.08, 0.45, -0.12), 0.02).ball((0.08, 0.52, -0.12), 0.09).mesh()
    return join(o, *fins, house, chim, tree), 1200, 35


def whale_tail():
    # The flukes, root at the origin, spreading behind along -Z and to both sides.
    pts = [(0.0, 0.05), (0.25, -0.05), (0.55, -0.25), (0.6, -0.4), (0.4, -0.3), (0.15, -0.28), (0.0, -0.18)]
    full = [(x, z) for x, z in pts] + [(-x, z) for x, z in reversed(pts[1:-1])]
    o = slab(full, 0.05)
    turned(o, rot_x(math.pi / 2))
    deform(o, lambda p: p + Vector((0, 0.08 * p.x * p.x, 0)))
    return o, 160, 30


def train_car():
    # An old carriage, centred, 2.4 wide, 2.6 tall, 5 long along Z: a curved roof that
    # overhangs, window dents down each side, bogies with wheels below.
    body = slab([(-1.1, -1.0), (1.1, -1.0), (1.15, 0.8), (0.9, 1.2), (0.0, 1.32), (-0.9, 1.2), (-1.15, 0.8)], 4.8, 0.06)
    wins = []
    for sd in (-1, 1):
        for k in range(5):
            z = -1.9 + k * 0.95
            wins.append(Meta(res=0.05).ell((sd * 1.12, 0.35, z), (0.05, 0.38, 0.32)).mesh())
    wheels = []
    for z in (-1.7, -1.1, 1.1, 1.7):
        for sd in (-1, 1):
            w = tube_ring(0.24, 0.07, 0, 5, 12)
            turned(w, rot_z(math.pi / 2), (sd * 0.95, -1.12, z))
            wheels.append(w)
    lamp = Meta(res=0.05).ball((0, 1.3, 2.5), 0.12).mesh()
    return join(body, *wins, *wheels, lamp), 700, 30


def tiny_house():
    # A crooked little cottage, origin at its doorstep, facing +Z: a steep leaning roof,
    # a bent chimney, a round window and a door.
    walls = slab([(-0.7, 0.0), (0.7, 0.0), (0.72, 1.0), (-0.68, 1.02)], 1.2, 0.03)
    roof = slab([(-0.9, 0.95), (0.95, 0.95), (0.1, 1.85)], 1.4, 0.04)
    deform(roof, lambda p: p + Vector((0.08 * (p.y - 0.95), 0, 0)))
    chim = sweep([(0.4, 1.2, -0.2), (0.45, 1.75, -0.2), (0.55, 1.95, -0.2)], lambda u: 0.09, 4)
    door = slab([(-0.15, 0.0), (0.15, 0.0), (0.15, 0.48), (0.0, 0.56), (-0.15, 0.48)], 0.06)
    turned(door, None, (0.25, 0, 0.62))
    win = tube_ring(0.13, 0.03, 0, 5, 14)
    turned(win, rot_x(math.pi / 2), (-0.3, 0.6, 0.62))
    o = join(walls, roof, chim, door, win)
    deform(o, lambda p: p + Vector((0.05 * p.y * p.y, 0, 0)))
    return o, 400, 30


def bus_stop():
    # A bus stop whose pole has gone wobbly, a round sign on top, and a little bench with
    # curly legs beside it. Origin at the foot of the pole.
    pole = sweep([(0, 0, 0), (0.06, 0.9, 0), (-0.05, 1.8, 0), (0.08, 2.5, 0)], lambda u: 0.05, 6)
    sign = lathe([(0.03, 0.0), (0.03, 0.42), (-0.03, 0.42), (-0.03, 0.0)], 20)
    turned(sign, rot_x(math.pi / 2), (0.08, 2.75, 0))
    bench = slab([(-1.1, 0.42), (1.1, 0.42), (1.1, 0.5), (-1.1, 0.5)], 0.5)
    turned(bench, None, (1.6, 0, 0))
    legs = []
    for x in (-0.9, 0.9):
        path = []
        for i in range(12):
            a = i / 11 * TAU * 0.9
            path.append((1.6 + x + 0.08 * math.sin(a), 0.42 - i / 11 * 0.35 + 0.04 * math.cos(a), 0))
        legs.append(sweep(path, lambda u: 0.035, 5))
    return join(pole, sign, bench, *legs), 400, 30


def paper_bird():
    # An origami crane, centred, beak to +Z: a folded body, a pointed neck and tail, and two
    # wings raised in a V. Thin but closed, so it shows from both sides.
    parts = []
    body = slab([(0.0, 0.08), (0.12, 0.0), (0.0, -0.06), (-0.12, 0.0)], 0.03)
    turned(body, rot_y(math.pi / 2))
    neck = slab([(0.0, 0.0), (0.42, 0.22), (0.44, 0.3), (0.38, 0.24), (0.0, 0.05)], 0.02)
    turned(neck, rot_y(-math.pi / 2), (0, 0, 0.05))
    tail = slab([(0.0, 0.0), (-0.38, 0.2), (-0.36, 0.24), (0.0, 0.05)], 0.02)
    turned(tail, rot_y(-math.pi / 2), (0, 0, -0.05))
    for sd in (-1, 1):
        w = slab([(0.0, -0.12), (0.5, 0.1), (0.0, 0.16)], 0.015)
        turned(w, rot_x(math.pi / 2))
        if sd < 0:
            deform(w, lambda p: Vector((-p.x, p.y, p.z)))
        turned(w, rot_z(sd * 0.45), (0, 0.04, 0))
        parts.append(w)
    return join(body, neck, tail, *parts), 160, 20


# ---------------------------------------------------------------------------------
# The basement: the music box and the furniture of its rooms.
# ---------------------------------------------------------------------------------


def music_box():
    # The music box, origin at its foot, 0.8 wide: a bowed lacquered box with a scalloped
    # rim, sitting on four ball-and-claw feet, a crank on one side.
    body = Meta(res=0.02)
    body.box((0, 0.19, 0), (0.33, 0.08, 0.2), 0.06)
    body.box((0, 0.3, 0), (0.37, 0.005, 0.24), 0.02)  # the rim it closes on
    o = body.mesh()
    deform(o, lambda p: Vector((p.x * (1.0 + 0.12 * math.sin(min(max(p.y - 0.06, 0), 0.24) / 0.24 * math.pi)), p.y, p.z)))
    rim = None
    feet = [Meta(res=0.012).ball((sx * 0.34, 0.06, sz * 0.2), 0.055).mesh() for sx in (-1, 1) for sz in (-1, 1)]
    crank = sweep([(0.38, 0.19, 0), (0.5, 0.19, 0), (0.5, 0.27, 0.06), (0.56, 0.27, 0.06)], lambda u: 0.014, 4)
    return join(o, rim, *feet, crank), 600, 35


def music_lid():
    # The lid, hinged along the back edge (the origin), opening upward: a curved panel with
    # a mirror oval inside.
    o = slab([(-0.42, 0.0), (0.42, 0.0), (0.42, 0.5), (0.3, 0.56), (-0.3, 0.56), (-0.42, 0.5)], 0.04)
    deform(o, lambda p: p + Vector((0, 0, -0.03 * (p.x / 0.42) ** 2)))
    mirror = Meta(res=0.015).ell((0, 0.28, 0.025), (0.18, 0.13, 0.01)).mesh()
    return join(o, mirror), 200, 30


def dancer():
    # A tiny ballerina on one toe, origin at the toe, 0.3 tall: tutu, arms in a ring overhead.
    m = Meta(res=0.008)
    m.cap((0, 0.0, 0), (0, 0.12, 0), 0.008)  # standing leg
    m.cap((0, 0.11, 0), (0.03, 0.1, -0.06), 0.007)  # the other leg out behind
    m.ell((0, 0.17, 0), (0.025, 0.05, 0.02))  # body
    m.ball((0, 0.235, 0), 0.02)  # head
    m.ball((0, 0.255, -0.012), 0.01)  # bun
    for sd in (-1, 1):
        m.chain([(sd * 0.02, 0.2, 0), (sd * 0.05, 0.25, 0), (sd * 0.025, 0.29, 0)], 0.006, 0.005)
    o = m.mesh()
    tutu2 = lathe([(0.003, 0.065), (-0.003, 0.065), (-0.003, 0.02), (0.003, 0.02)], 20)
    turned(tutu2, None, (0, 0.13, 0))
    return join(o, tutu2), 300, 40


def plinth():
    # A fluted pedestal that bulges at its waist, origin at its foot, 0.9 tall, 1.2 across.
    prof = [(0.9, 0.0), (0.9, 0.6), (0.85, 0.62), (0.8, 0.5), (0.55, 0.42), (0.35, 0.48), (0.12, 0.52), (0.08, 0.62), (0.0, 0.62)]
    def shape(th, y, r, u):
        return r * (1.0 - 0.05 * max(0.0, math.cos(th * 10)) ** 2 * smoothstep(0.1, 0.2, y) * smoothstep(0.8, 0.7, y)), y, 0.0
    o = lathe(prof, 30, shape)
    deform(o, lambda p: p + Vector((0.04 * p.y * p.y, 0, 0)))  # a touch of lean
    return o, 400, 35


def armchair():
    # A squashy wingback armchair, slightly lopsided, on stubby turned feet. Origin at the
    # floor, facing +Z; seat at 0.5, back to 1.35.
    m = Meta(res=0.04)
    m.ell((0, 0.4, 0.05), (0.55, 0.18, 0.48))  # seat cushion
    m.ell((0, 0.85, -0.38), (0.5, 0.5, 0.14), rot_x(-0.12))  # back
    m.ball((0, 1.3, -0.42), 0.26)  # the rounded top
    for sd in (-1, 1):
        m.ell((sd * 0.5, 0.55, 0.05), (0.13, 0.22, 0.45))  # arms
        m.ball((sd * 0.5, 0.75, 0.42), 0.15)  # scrolled arm fronts
        m.ell((sd * 0.48, 1.05, -0.25), (0.1, 0.3, 0.2))  # wings
    o = m.mesh()
    deform(o, lambda p: p + Vector((0.04 * p.y, 0, 0)))
    feet = [lathe([(0.3, 0.06), (0.2, 0.08), (0.1, 0.05), (0.0, 0.07)], 8) for _ in range(4)]
    for f, (sx, sz) in zip(feet, [(-1, -1), (1, -1), (-1, 1), (1, 1)]):
        turned(f, None, (sx * 0.45, 0, sz * 0.38))
    return join(o, *feet), 700, 35


# ---------------------------------------------------------------------------------
# Hard-surface helpers for the third batch: real objects, a little soft at the edges.
# ---------------------------------------------------------------------------------


def box(c, half, bevel=0.0, rot=None, segs=1):
    """A box centred on `c` with half-extents `half`, its edges bevelled by `bevel`."""
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    for v in bm.verts:
        v.co = Vector((v.co.x * half[0] * 2, v.co.y * half[1] * 2, v.co.z * half[2] * 2))
    if bevel > 0:
        bmesh.ops.bevel(bm, geom=list(bm.edges) + list(bm.verts), offset=min(bevel, min(half) * 0.9), segments=segs, affect="EDGES", profile=0.5)
    o = from_bmesh(bm)
    turned(o, rot, c)
    return o


def rod(a, b, r, sides=6):
    """A plain round bar from a to b."""
    return sweep([a, b], lambda u: r, sides)


def sag(o, k, w=1.0):
    """Remembered, not measured: tops droop a little and verticals lean."""
    return deform(o, lambda p: p + Vector((k * 0.6 * p.y * p.y / max(w, 0.1), -k * 0.5 * (p.x / max(w, 0.1)) ** 2, 0)))


# ---------------------------------------------------------------------------------
# The recurring real place (place.rs). Each motif is split by tone so the game can colour
# it: base (the place's colour), D dark, A accent, L light. Origin on the floor at the
# motif's centre, facing +Z, metres. Sized to match the old primitive stacks.
# ---------------------------------------------------------------------------------


def pl_seats():
    # Two bus seats: padded cushions and backs on a moulded shell, a grab pole beside them.
    cush = []
    for x in (-0.5, 0.5):
        cush.append(box((x, 0.58, 0.02), (0.4, 0.08, 0.37), 0.06, segs=2))
        b = box((x, 1.08, -0.36), (0.4, 0.42, 0.07), 0.06, rot_x(-0.12), segs=2)
        cush.append(b)
    base = join(*cush)
    lumps(base, 0.012, 6.0, 1.0)
    shell = []
    for x in (-0.5, 0.5):
        shell.append(box((x, 0.47, 0.0), (0.42, 0.04, 0.4), 0.02))
        shell.append(box((x, 1.08, -0.45), (0.42, 0.46, 0.03), 0.02, rot_x(-0.12)))
        shell.append(box((x, 0.22, 0.05), (0.06, 0.22, 0.06), 0.02))
    shell.append(box((0, 0.03, 0.05), (0.95, 0.03, 0.12), 0.01))
    dark = join(*shell)
    acc = [rod((1.05, 0.0, 0.4), (1.05, 2.3, 0.4), 0.04, 8)]
    for x in (-0.5, 0.5):
        acc.append(sweep([(x - 0.2, 1.48, -0.5), (x - 0.18, 1.62, -0.48), (x + 0.18, 1.62, -0.48), (x + 0.2, 1.48, -0.5)], lambda u: 0.025, 6))
    acc.append(box((1.05, 1.0, 0.4), (0.05, 0.05, 0.05), 0.02))
    accent = join(*acc)
    return {"": (base, 500), "D": (dark, 260), "A": (accent, 220)}


def pl_sign():
    # A bus-stop flag: a tapered post with a collar, a rounded panel with a timetable case,
    # and a roundel on top.
    post = join(sweep([(0, 0, 0), (0, 3.3, 0)], lambda u: 0.07 - 0.02 * u, 8), box((0, 0.06, 0), (0.14, 0.06, 0.14), 0.03), box((0, 2.45, 0), (0.1, 0.04, 0.1), 0.02))
    case = box((0, 1.4, 0.07), (0.3, 0.4, 0.03), 0.02)
    dark = join(post, case)
    panel = box((0, 2.9, 0.0), (0.6, 0.42, 0.04), 0.08, segs=2)
    base = join(panel, box((0, 1.4, 0.1), (0.26, 0.36, 0.01)))
    rnd = lathe([(0.05, 0.0), (0.05, 0.38), (0.03, 0.44), (-0.03, 0.44), (-0.05, 0.38), (-0.05, 0.0)], 24)
    turned(rnd, rot_x(math.pi / 2), (0, 3.62, 0))
    bar = box((0, 3.62, 0), (0.5, 0.08, 0.07), 0.02)
    light = join(rnd, bar)
    return {"": (base, 200), "D": (dark, 240), "L": (light, 200)}


def pl_machines():
    # Two front-loading washers: rounded bodies, a control strip with dials, round doors.
    bodies, darks, glass = [], [], []
    for x in (-0.55, 0.55):
        bodies.append(box((x, 0.82, 0.0), (0.46, 0.76, 0.44), 0.06, segs=2))
        darks.append(box((x, 1.45, 0.45), (0.4, 0.08, 0.02), 0.01))
        for dx in (-0.25, 0.22):
            d = lathe([(0.04, 0.0), (0.04, 0.06), (0.0, 0.06)], 12)
            turned(d, rot_x(math.pi / 2), (x + dx, 1.45, 0.47))
            darks.append(d)
        rim = tube_ring(0.3, 0.05, 0.0, 8, 28)
        turned(rim, rot_x(math.pi / 2), (x, 0.82, 0.46))
        darks.append(rim)
        darks.append(box((x + 0.3, 0.82, 0.5), (0.03, 0.08, 0.03), 0.01))
        for fx in (-0.38, 0.38):
            darks.append(box((x + fx, 0.03, 0.34), (0.05, 0.03, 0.05), 0.01))
        dome = lathe([(0.0, 0.0), (0.04, 0.12), (0.07, 0.2), (0.09, 0.27), (0.07, 0.3)], 20, cap_top=False)
        turned(dome, rot_x(math.pi / 2), (x, 0.82, 0.42))
        glass.append(dome)
    return {"": (join(*bodies), 300), "D": (join(*darks), 500), "A": (join(*glass), 260)}


def pl_shelves():
    # A shop shelving unit: uprights, four shelves with lips, and goods: boxes, jars, tins.
    fr = [box((sx * 0.92, 1.1, 0), (0.04, 1.1, 0.24), 0.01) for sx in (-1, 1)]
    fr.append(box((0, 1.1, -0.23), (0.92, 1.1, 0.015)))
    for y in (0.08, 0.45, 1.1, 1.75):
        fr.append(box((0, y, 0), (0.9, 0.025, 0.24), 0.01))
        fr.append(box((0, y + 0.04, 0.23), (0.9, 0.04, 0.01)))
    dark = join(*fr)
    a_goods, b_goods = [], []
    k = 0
    for y in (0.45, 1.1, 1.75):
        x = -0.8
        while x < 0.75:
            k += 1
            w = 0.1 + 0.06 * ((k * 7) % 3)
            h = 0.18 + 0.05 * ((k * 5) % 4)
            if k % 3 == 0:
                g = lathe([(h, 0.0), (h, w * 0.6), (h * 0.85, w * 0.7), (0.0, w * 0.7)], 10)
                turned(g, None, (x + w * 0.5, y + 0.03, 0.02))
            else:
                g = box((x + w * 0.5, y + 0.03 + h * 0.5, 0.02), (w * 0.45, h * 0.5, 0.15), 0.01)
            (a_goods if k % 2 else b_goods).append(g)
            x += w + 0.03
    return {"D": (dark, 300), "": (join(*b_goods), 500), "A": (join(*a_goods), 500)}


def pl_lift():
    # Brushed lift doors in a heavy surround, a call panel and the floor arrow overhead.
    fr = [box((sx * 0.7, 1.2, 0), (0.1, 1.2, 0.15), 0.02) for sx in (-1, 1)]
    fr.append(box((0, 2.45, 0), (0.8, 0.1, 0.15), 0.02))
    fr.append(box((1.05, 1.2, 0.1), (0.1, 0.25, 0.03), 0.02))
    for y in (1.12, 1.28):
        b = lathe([(0.02, 0.0), (0.02, 0.04), (0.0, 0.04)], 10)
        turned(b, rot_x(math.pi / 2), (1.05, y, 0.13))
        fr.append(b)
    fr.append(box((0, 2.75, 0.06), (0.3, 0.14, 0.03), 0.02))
    dark = join(*fr)
    leaves = [box((sx * 0.31, 1.1, 0.05), (0.3, 1.1, 0.04), 0.008) for sx in (-1, 1)]
    for sx in (-1, 1):
        for y in (0.6, 1.6):
            leaves.append(box((sx * 0.31, y, 0.09), (0.26, 0.005, 0.005)))
    base = join(*leaves)
    arrow = slab([(-0.12, 2.68), (0.12, 2.68), (0.0, 2.84)], 0.02)
    turned(arrow, None, (0, 0, 0.1))
    return {"": (base, 160), "D": (dark, 300), "L": (arrow, 20)}


def pl_stairs():
    # Five concrete steps with metal nosings, a side stringer and a handrail on posts.
    steps = []
    for i in range(5):
        h = 0.3 + 0.3 * i
        steps.append(box((0, h * 0.5, -0.8 + 0.4 * i), (0.7, h * 0.5, 0.2), 0.015))
    base = join(*steps)
    lumps(base, 0.01, 4.0, 3.0)
    nos = [box((0, 0.3 + 0.3 * i, -0.62 + 0.4 * i), (0.68, 0.02, 0.025), 0.005) for i in range(5)]
    accent = join(*nos)
    dk = [box((0.74, 0.8, 0.0), (0.04, 0.8, 1.0), 0.01)]
    rail_pts = []
    for i in range(5):
        z = -0.8 + 0.4 * i
        top = 0.3 + 0.3 * i
        dk.append(rod((0.74, top, z), (0.74, top + 0.9, z), 0.025))
        rail_pts.append((0.74, top + 0.92, z))
    dk.append(sweep([(0.74, 1.05, -1.1)] + rail_pts + [(0.74, 2.42, 0.95)], lambda u: 0.035, 6))
    return {"": (base, 200), "A": (accent, 60), "D": (join(*dk), 300)}


def pl_booth():
    # A diner booth: two tufted benches with rolled tops facing over a table on a pedestal,
    # a mug, a napkin box and a menu on it.
    bench = []
    for sz in (-1, 1):
        bench.append(box((0, 0.45, sz * 0.72), (0.8, 0.12, 0.3), 0.08, segs=2))
        bench.append(box((0, 0.95, sz * 0.98), (0.8, 0.45, 0.09), 0.08, segs=2))
        roll = sweep([(-0.8, 1.42, sz * 0.98), (0.8, 1.42, sz * 0.98)], lambda u: 0.1, 10)
        bench.append(roll)
        for x in (-0.5, 0.0, 0.5):
            bench.append(Meta(res=0.03).ball((x, 0.95, sz * 0.89), 0.03).mesh())
    base = join(*bench)
    dk = [box((0, 0.84, 0), (0.7, 0.03, 0.36), 0.02)]
    dk.append(lathe([(0.81, 0.04), (0.6, 0.05), (0.08, 0.06), (0.02, 0.2), (0.0, 0.26)], 12))
    for sz in (-1, 1):
        dk.append(box((0, 0.17, sz * 0.72), (0.78, 0.17, 0.26), 0.01))
    dark = join(*dk)
    mug = lathe([(0.0, 0.0), (0.0, 0.06), (0.16, 0.06), (0.16, 0.045), (0.02, 0.045)], 12, cap_top=False)
    handle = tube_ring(0.04, 0.012, 0.0, 5, 10)
    turned(handle, rot_z(math.pi / 2), (0.065, 0.08, 0))
    m = join(mug, handle)
    turned(m, None, (0.35, 0.87, 0.08))
    nap = box((-0.3, 0.94, -0.1), (0.08, 0.07, 0.05), 0.01)
    menu = box((-0.05, 0.88, 0.15), (0.14, 0.008, 0.2), 0.004, rot_y(0.3))
    return {"": (base, 600), "D": (dark, 200), "A": (join(m, nap, menu), 180)}


def pl_bench():
    # A park bench: wooden slats on cast-iron ends with scrolled arms.
    sl = []
    for i in range(4):
        sl.append(box((0, 0.48, -0.2 + i * 0.13), (0.95, 0.025, 0.05), 0.012))
    for i in range(3):
        sl.append(box((0, 0.72 + i * 0.13, -0.3 - i * 0.03), (0.95, 0.05, 0.022), 0.012, rot_x(-0.18)))
    base = join(*sl)
    lumps(base, 0.006, 9.0, 5.0)
    ends = []
    for x in (-0.82, 0.82):
        leg = [(x, 0.0, 0.25), (x, 0.25, 0.18), (x, 0.46, 0.05), (x, 0.46, -0.25), (x, 0.7, -0.3), (x, 1.05, -0.38)]
        ends.append(sweep(leg, lambda u: 0.035, 6))
        ends.append(sweep([(x, 0.0, -0.25), (x, 0.25, -0.2), (x, 0.46, -0.18)], lambda u: 0.035, 6))
        arm = []
        for i in range(16):
            a = i / 15 * TAU * 0.85
            r = 0.07 * (1 - i / 22)
            arm.append((x, 0.62 + (0.05 if i == 0 else 0) + r * math.sin(a), 0.2 - i / 15 * 0.35 + r * math.cos(a) * 0.6))
        ends.append(sweep([(x, 0.47, 0.18), (x, 0.62, 0.22)] + arm[1:], lambda u: 0.028, 6))
    return {"": (base, 220), "D": (join(*ends), 360)}


def pl_lamp():
    # A street lamp: a fluted post on a stepped base, a crook arm and a lantern hood; the
    # glass glows.
    post = lathe([(3.1, 0.06), (1.0, 0.07), (0.6, 0.09), (0.5, 0.14), (0.25, 0.14), (0.2, 0.2), (0.0, 0.2)], 10)
    arm = sweep([(0, 3.05, 0), (0, 3.4, 0), (0.08, 3.6, 0), (0.0, 3.85, 0)], lambda u: 0.05, 6)
    hood = lathe([(4.05, 0.0), (4.0, 0.08), (3.82, 0.42), (3.76, 0.4), (3.74, 0.0)], 8)
    cage = [rod((math.sin(a) * 0.3, 3.0, math.cos(a) * 0.3), (math.sin(a) * 0.38, 3.75, math.cos(a) * 0.38), 0.015, 4) for a in (0.4, 2.0, 3.5, 5.1)]
    dark = join(post, arm, hood, *cage, box((0, 2.98, 0), (0.24, 0.03, 0.24), 0.02))
    glass = lathe([(3.74, 0.36), (3.4, 0.33), (3.05, 0.27), (3.0, 0.0)], 8, cap_bottom=True)
    return {"D": (dark, 360), "L": (glass, 60)}


def pl_railing():
    # A railing: round handrail and mid rail between posts with ball finials.
    rails = join(sweep([(-1.15, 1.0, 0), (1.15, 1.0, 0)], lambda u: 0.04, 8), sweep([(-1.1, 0.55, 0), (1.1, 0.55, 0)], lambda u: 0.025, 6))
    posts = []
    for x in (-1.0, 0.0, 1.0):
        posts.append(lathe([(1.0, 0.04), (0.08, 0.04), (0.04, 0.08), (0.0, 0.1)], 8))
        turned(posts[-1], None, (x, 0, 0))
        posts.append(Meta(res=0.02).ball((x, 1.06, 0), 0.06).mesh())
    for x in (-0.75, -0.5, -0.25, 0.25, 0.5, 0.75):
        posts.append(rod((x, 0.04, 0), (x, 1.0, 0), 0.012, 4))
    return {"A": (rails, 100), "D": (join(*posts), 340)}


def pl_lockers():
    # A bank of three school lockers: dented doors, vent slots, number plates and handles.
    doors = []
    for i in range(3):
        x = (i - 1) * 0.62
        d = box((x, 1.0, 0.0), (0.29, 0.98, 0.25), 0.015)
        deform(d, lambda p, x=x, i=i: p + Vector((0, 0, -0.02 * math.exp(-((p.x - x - 0.05) ** 2 + (p.y - 0.8 - i * 0.2) ** 2) * 30) if p.z > 0.2 else 0)))
        doors.append(d)
    base = join(*doors)
    dk = [box((0, 2.02, 0), (0.95, 0.03, 0.27), 0.01), box((0, 0.03, 0), (0.95, 0.03, 0.27), 0.01)]
    for i in range(3):
        x = (i - 1) * 0.62
        for k in range(4):
            dk.append(box((x, 1.72 + k * 0.06, 0.255), (0.14, 0.012, 0.008)))
        dk.append(box((x, 1.48, 0.258), (0.07, 0.04, 0.006)))
    acc = []
    for i in range(3):
        x = (i - 1) * 0.62
        acc.append(box((x + 0.2, 1.0, 0.27), (0.02, 0.1, 0.02), 0.008))
    return {"": (base, 300), "D": (join(*dk), 300), "A": (join(*acc), 60)}


def pl_door():
    # A fire door: deep frame, a panelled leaf with a wired-glass window, a push bar.
    fr = join(box((-0.6, 1.1, 0), (0.07, 1.12, 0.15), 0.02), box((0.6, 1.1, 0), (0.07, 1.12, 0.15), 0.02), box((0, 2.25, 0), (0.67, 0.07, 0.15), 0.02), box((0, 2.42, 0.08), (0.25, 0.08, 0.03), 0.02))
    leaf = box((0, 1.1, 0), (0.53, 1.05, 0.045), 0.012)
    pans = [box((0, 0.55, 0.05), (0.38, 0.35, 0.01), 0.01)]
    base = join(leaf, *pans)
    bar = join(sweep([(-0.4, 1.0, 0.07), (-0.4, 1.0, 0.14), (0.4, 1.0, 0.14), (0.4, 1.0, 0.07)], lambda u: 0.022, 6), box((0.42, 1.1, 0.06), (0.03, 0.12, 0.02), 0.01))
    win = box((0, 1.7, 0.03), (0.25, 0.2, 0.02))
    wires = [box((x, 1.7, 0.055), (0.004, 0.2, 0.003)) for x in (-0.12, 0.0, 0.12)] + [box((0, y, 0.055), (0.25, 0.004, 0.003)) for y in (1.6, 1.8)]
    return {"D": (join(fr, *wires), 260), "": (base, 120), "A": (bar, 100), "L": (win, 12)}


def pl_pillar():
    # A tiled station column: a moulded plinth, a round shaft with a seam every so often,
    # a coloured band at head height and a flared top.
    shaft = lathe([(3.1, 0.3), (3.0, 0.36), (2.85, 0.3), (2.85, 0.28), (0.25, 0.28), (0.2, 0.3), (0.2, 0.0)], 16, lambda th, y, r, u: (r * (1.0 - 0.015 * (abs(math.sin(th * 8)) > 0.95)), y, 0.0))
    lumps(shaft, 0.004, 5.0, 2.0)
    base = lathe([(0.22, 0.0), (0.22, 0.45), (0.17, 0.42), (0.12, 0.36), (0.0, 0.36)], 16, cap_top=False)
    deform(base, lambda p: Vector((p.x * (1 + 0.15 * abs(math.sin(math.atan2(p.x, p.z) * 2)) ** 4), p.y, p.z * (1 + 0.15 * abs(math.sin(math.atan2(p.x, p.z) * 2)) ** 4))))
    band = lathe([(1.35, 0.3), (1.35, 0.31), (1.05, 0.31), (1.05, 0.3)], 16, cap_top=False, cap_bottom=False)
    return {"": (shaft, 300), "D": (base, 200), "A": (band, 64)}


def pl_clock():
    # A station clock on a post: a deep round case, numerals as ticks, hands at ten to six.
    post = join(sweep([(0, 0, 0), (0, 2.2, 0)], lambda u: 0.06, 8), box((0, 2.2, 0), (0.08, 0.06, 0.08), 0.02), lathe([(0.0, 0.18), (0.08, 0.16), (0.12, 0.0)], 10))
    case = lathe([(0.11, 0.0), (0.11, 0.5), (0.08, 0.53), (-0.08, 0.53), (-0.11, 0.5), (-0.11, 0.0)], 32)
    turned(case, rot_x(math.pi / 2), (0, 2.7, 0))
    ticks = []
    for k in range(12):
        a = k / 12 * TAU
        L = 0.07 if k % 3 == 0 else 0.04
        ticks.append(box((math.sin(a) * 0.4, 2.7 + math.cos(a) * 0.4, 0.12), (0.012 if k % 3 else 0.02, L, 0.006), 0, rot_z(-a)))
    hands = [box((0.0, 2.7 + 0.16, 0.13), (0.015, 0.16, 0.006), 0, None), box((0.12, 2.7 - 0.06, 0.13), (0.018, 0.13, 0.006), 0, rot_z(math.radians(-110)))]
    turned(hands[0], None, (0, 0, 0))
    dark = join(post, case, *ticks, *hands)
    face = lathe([(0.005, 0.0), (0.005, 0.49), (-0.005, 0.49), (-0.005, 0.0)], 32)
    turned(face, rot_x(math.pi / 2), (0, 2.7, 0.11))
    return {"D": (dark, 400), "A": (face, 70)}


def pl_barrier():
    # A car-park barrier: a squat cabinet with a hood, the striped boom resting on a fork.
    cab = join(box((-1.0, 0.55, 0), (0.18, 0.55, 0.18), 0.03), box((-1.0, 1.12, 0), (0.22, 0.04, 0.22), 0.02), box((-0.8, 1.1, 0), (0.05, 0.08, 0.06), 0.02))
    fork = join(rod((1.0, 0.0, 0), (1.0, 1.0, 0), 0.03), sweep([(0.92, 1.2, 0), (0.95, 1.06, 0), (1.05, 1.06, 0), (1.08, 1.2, 0)], lambda u: 0.02, 5))
    dark = join(cab, fork)
    stripes = [[], []]
    for i in range(6):
        x0 = -0.78 + i * 0.32
        s = box((x0 + 0.16, 1.12, 0), (0.16, 0.055, 0.045), 0.01)
        stripes[i % 2].append(s)
    return {"D": (dark, 260), "": (join(*stripes[0]), 80), "A": (join(*stripes[1]), 80)}


def pl_desk():
    # A school desk: a sloped lid with a pencil groove, steel legs, a book, and a little
    # anglepoise lamp whose shade glows.
    top = box((0, 0.8, 0), (0.8, 0.035, 0.4), 0.015, rot_x(0.06))
    groove = box((0, 0.83, -0.33), (0.7, 0.012, 0.02), 0)
    bx = box((0, 0.65, -0.05), (0.75, 0.1, 0.33), 0.01)
    base = join(top, bx)
    legs = [rod((sx * 0.72, 0.0, sz * 0.34), (sx * 0.7, 0.6, sz * 0.32), 0.022) for sx in (-1, 1) for sz in (-1, 1)]
    legs += [rod((sx * 0.72, 0.12, -0.34), (sx * 0.72, 0.12, 0.34), 0.016) for sx in (-1, 1)]
    stem = sweep([(-0.5, 0.82, -0.1), (-0.5, 1.02, -0.15), (-0.42, 1.22, -0.05), (-0.45, 1.3, 0.05)], lambda u: 0.015, 5)
    foot = lathe([(0.84, 0.0), (0.84, 0.08), (0.82, 0.09), (0.0, 0.09)], 10)
    turned(foot, None, (-0.5, 0.0, -0.1))
    dark = join(*legs, stem, foot, groove)
    shade = lathe([(1.38, 0.03), (1.34, 0.08), (1.24, 0.14), (1.24, 0.0)], 10)
    turned(shade, None, (-0.45, 0, 0.05))
    book = join(box((0.25, 0.87, 0.02), (0.22, 0.02, 0.16), 0.006, rot_y(-0.2)), box((0.22, 0.9, 0.0), (0.2, 0.012, 0.15), 0.006, rot_y(-0.35)))
    return {"": (base, 140), "D": (dark, 300), "L": (shade, 50), "A": (book, 40)}


def pl_tree():
    # A park tree: a gnarled trunk splitting into branches, and lumpy canopy clumps.
    tr = [sweep([(0, 0, 0), (0.05, 0.8, 0.02), (-0.05, 1.6, 0.0), (0.0, 2.1, 0.0)], lambda u: 0.32 - 0.14 * u, 8)]
    for a, L in ((0.4, 1.1), (2.4, 0.9), (4.2, 1.2)):
        tr.append(sweep([(0, 1.9, 0), (math.sin(a) * L * 0.5, 2.4, math.cos(a) * L * 0.5), (math.sin(a) * L, 2.9, math.cos(a) * L)], lambda u: 0.14 - 0.1 * u, 6))
    roots = []
    for a in (0.3, 1.9, 3.6, 5.0):
        roots.append(sweep([(0, 0.4, 0), (math.sin(a) * 0.4, 0.1, math.cos(a) * 0.4), (math.sin(a) * 0.6, -0.02, math.cos(a) * 0.6)], lambda u: 0.14 - 0.1 * u, 5))
    trunk = join(*tr, *roots)
    lumps(trunk, 0.03, 3.0, 4.0)
    m = Meta(res=0.12)
    for (x, y, z, r) in ((0.0, 2.8, 0.0, 1.2), (0.6, 3.2, 0.3, 0.9), (-0.7, 3.0, -0.3, 0.9), (0.2, 3.6, -0.4, 0.8), (-0.3, 2.6, 0.7, 0.7), (0.7, 2.6, -0.6, 0.7)):
        m.ball((x, y, z), r)
    can = m.mesh()
    lumps(can, 0.18, 1.6, 7.0)
    return {"D": (trunk, 260), "": (can, 500)}


PLACE_MOTIFS = [
    ("Seats", pl_seats), ("Sign", pl_sign), ("Machines", pl_machines), ("Shelves", pl_shelves),
    ("Lift", pl_lift), ("Stairs", pl_stairs), ("Booth", pl_booth), ("Bench", pl_bench),
    ("Lamp", pl_lamp), ("Railing", pl_railing), ("Lockers", pl_lockers), ("Door", pl_door),
    ("Pillar", pl_pillar), ("Clock", pl_clock), ("Barrier", pl_barrier), ("Desk", pl_desk),
    ("Tree", pl_tree),
]


PLACE_TONES = {
    "Seats": "_DA", "Sign": "_DL", "Machines": "_DA", "Shelves": "_DA", "Lift": "_DL", "Stairs": "_AD",
    "Booth": "_DA", "Bench": "_D", "Lamp": "DL", "Railing": "AD", "Lockers": "_DA", "Door": "_ADL",
    "Pillar": "_DA", "Clock": "DA", "Barrier": "_DA", "Desk": "_ADL", "Tree": "_D",
}


def _place_parts():
    """One PARTS entry per motif and tone: PlSeats (base), PlSeatsD (dark), PlSeatsA (accent),
    PlLampL (light). A motif is built once; each tone is its own object."""
    cache = {}
    out = {}
    for motif, fn in PLACE_MOTIFS:
        for t in PLACE_TONES[motif]:
            key = "" if t == "_" else t

            def build(motif=motif, fn=fn, key=key):
                if motif not in cache:
                    cache[motif] = fn()
                obj, tris = cache[motif][key]
                return obj, tris, 30

            out[f"Pl{motif}{key}"] = build
    return out


# ---------------------------------------------------------------------------------
# Floating island floors: tile tops (for the tiled dreams) and hanging undersides.
# Tiles are unit size like Mesh::Cube (x, z -0.5..0.5, y -0.5..0.5), walkable top at
# y 0.5 kept flat. Undersides hang from y 0.5 to a tip at y -0.5, radius 0.5.
# ---------------------------------------------------------------------------------


def _tile_base(chip, seed):
    o = box((0, 0, 0), (0.5, 0.5, 0.5), 0.0)
    remesh(o, 0.04)
    def f(p, seed=seed):
        # Chip the edges a little, never the walking surface.
        e = max(abs(p.x), abs(p.z))
        n = noise.noise(p * 5.0 + Vector((seed, seed * 2, 0)))
        k = smoothstep(0.42, 0.5, e) * chip * (0.5 + n)
        q = Vector((p.x * (1 - k * 0.15), p.y, p.z * (1 - k * 0.15)))
        if p.y > 0.45:
            q.y = 0.5 - k * 0.25 * smoothstep(0.46, 0.5, e)
        return q
    return deform(o, f)


def tile_stone():
    # Worn flagstone, split into four slabs with sunk joints and a crack across one.
    o = _tile_base(0.6, 1.0)
    def f(p):
        if p.y > 0.45:
            j = min(abs(p.x), abs(p.z))
            d = 0.04 * smoothstep(0.03, 0.0, j)
            crack = 0.03 * smoothstep(0.02, 0.0, abs(p.z - 0.25 - 0.15 * math.sin(p.x * 9))) * (p.x > 0)
            return Vector((p.x, p.y - d - crack, p.z))
        return p
    deform(o, f)
    return o, 260, 25


def tile_floor():
    # Square tiles with grout lines (the uncanny and trippy dreams: lino, waiting rooms).
    o = _tile_base(0.25, 2.0)
    def f(p):
        if p.y > 0.45:
            gx = abs(((p.x + 0.5) * 3) % 1 - 0.5)
            gz = abs(((p.z + 0.5) * 3) % 1 - 0.5)
            d = 0.03 * max(smoothstep(0.43, 0.49, gx), smoothstep(0.43, 0.49, gz))
            return Vector((p.x, p.y - d, p.z))
        return p
    deform(o, f)
    return o, 320, 25


def tile_soft():
    # A cushion of cloud-felt: puffed sides, a quilted dimple, the top only just domed.
    o = _tile_base(0.0, 3.0)
    def f(p):
        e = max(abs(p.x), abs(p.z))
        side = 1.0 + 0.06 * math.cos(p.y * math.pi)
        y = p.y
        if p.y > 0.45:
            y = 0.5 + 0.03 * (1 - smoothstep(0.0, 0.5, e)) - 0.04 * smoothstep(0.08, 0.0, Vector((p.x, 0, p.z)).length)
        return Vector((p.x * side, y, p.z * side))
    deform(o, f)
    smooth(o, 0.4, 2)
    return o, 260, 50


def tile_earth():
    # Packed earth bound by roots: roots creep over the edges and down the sides.
    o = _tile_base(0.8, 4.0)
    lumps(o, 0.02, 4.0, 4.0, mask=lambda c: 1.0 if c.y < 0.45 else 0.0)
    roots = []
    for k, (x, z, dx, dz) in enumerate(((-0.5, -0.2, 1, 0.3), (0.5, 0.3, -1, -0.2), (0.1, 0.5, 0.2, -1))):
        path = []
        for i in range(8):
            u = i / 7
            path.append((x + dx * u * 0.25 + 0.03 * math.sin(i * 1.7), 0.5 - 0.6 * (1 - u) ** 2 + 0.015, z + dz * u * 0.25))
        path.reverse()
        roots.append(sweep(path, lambda u: 0.025 + 0.01 * u, 5))
    return join(o, *roots), 360, 30


def under_rock():
    # A stalactite cluster: a broad rocky cone splitting into hanging points.
    m = Meta(res=0.05)
    m.ell((0, 0.35, 0), (0.5, 0.2, 0.5))
    for k, (x, z, L, r) in enumerate(((0.0, 0.0, 1.0, 0.24), (0.22, 0.15, 0.6, 0.14), (-0.2, 0.18, 0.7, 0.13), (0.1, -0.25, 0.5, 0.13), (-0.25, -0.12, 0.45, 0.1))):
        m.cap((x, 0.3, z), (x * 0.8, 0.5 - L, z * 0.8), r)
    o = m.mesh()
    deform(o, lambda p: Vector((p.x, min(p.y, 0.5), p.z)))
    lumps(o, 0.05, 3.0, 2.0)
    return o, 300, 30


def under_rock2():
    # Layered strata: stepped ledges narrowing to a single long point.
    prof = [(0.5, 0.5), (0.38, 0.48), (0.34, 0.38), (0.22, 0.36), (0.18, 0.26), (0.02, 0.24), (-0.05, 0.15), (-0.25, 0.12), (-0.5, 0.0)]
    o = lathe(prof, 12, lambda th, y, r, u: (r * (1 + 0.15 * noise.noise(Vector((math.cos(th) * 2, math.sin(th) * 2, y * 3)))), y, 0.0))
    deform(o, lambda p: Vector((p.x + 0.08 * (0.5 - p.y) ** 2, p.y, p.z)))
    return o, 260, 25


def under_roots():
    # A root ball: earth hanging in a clump, roots trailing out of it, one long one.
    m = Meta(res=0.05)
    m.ell((0, 0.3, 0), (0.5, 0.25, 0.5))
    m.ell((0.05, 0.05, -0.02), (0.3, 0.25, 0.3))
    o = m.mesh()
    deform(o, lambda p: Vector((p.x, min(p.y, 0.5), p.z)))
    lumps(o, 0.04, 4.0, 5.0)
    roots = []
    for k in range(7):
        a = k * 0.9
        L = 0.45 + 0.35 * ((k * 3) % 4) / 3 + (0.5 if k == 2 else 0)
        path = [(math.sin(a) * 0.3, 0.2, math.cos(a) * 0.3)]
        for i in range(1, 7):
            u = i / 6
            path.append((math.sin(a) * (0.3 + 0.1 * u) + 0.04 * math.sin(i * 2 + k), 0.2 - L * u, math.cos(a) * (0.3 + 0.1 * u) + 0.04 * math.cos(i * 2 + k)))
        roots.append(sweep(path, lambda u: 0.04 * (1 - u) + 0.006, 5))
    return join(o, *roots), 420, 30


def under_found():
    # Concrete foundations that just stop: a slab, a stub column with bent rebar, a pipe.
    o = box((0, 0.3, 0), (0.48, 0.2, 0.48), 0.02)
    col = box((0.1, -0.05, -0.05), (0.2, 0.25, 0.2), 0.01)
    deform(col, lambda p: Vector((p.x, p.y - (0.12 * (noise.noise(p * 6) + 0.5) if p.y < -0.2 else 0.0), p.z)))
    bars = []
    for (x, z, bx) in ((0.0, -0.2, -0.06), (0.22, -0.2, 0.08), (0.0, 0.1, -0.1), (0.22, 0.12, 0.05)):
        bars.append(sweep([(x, -0.2, z), (x, -0.38, z), (x + bx, -0.5, z + 0.03)], lambda u: 0.012, 4))
    pipe = sweep([(-0.3, 0.1, 0.25), (-0.3, -0.25, 0.25), (-0.25, -0.32, 0.3)], lambda u: 0.04, 8, tip=False)
    return join(o, col, *bars, pipe), 260, 30


def under_cloud():
    # Soft stuff: a heap of cloud lobes, flat on top.
    m = Meta(res=0.05)
    for (x, y, z, r) in ((0, 0.25, 0, 0.42), (0.25, 0.15, 0.2, 0.25), (-0.25, 0.1, 0.15, 0.25), (0.15, 0.05, -0.25, 0.25), (-0.18, 0.0, -0.2, 0.22), (0.0, -0.2, 0.0, 0.22), (0.05, -0.38, 0.05, 0.12)):
        m.ball((x, y, z), r)
    o = m.mesh()
    deform(o, lambda p: Vector((p.x, min(p.y, 0.5), p.z)))
    return o, 300, 60


FLOOR = {
    "TileStone": tile_stone,
    "TileFloor": tile_floor,
    "TileSoft": tile_soft,
    "TileEarth": tile_earth,
    "UnderRock": under_rock,
    "UnderRock2": under_rock2,
    "UnderRoots": under_roots,
    "UnderFound": under_found,
    "UnderCloud": under_cloud,
}


# ---------------------------------------------------------------------------------
# First-person hands. Origin at the wrist, fingers up +Y, palm facing +Z (towards your
# eyes), metres. Fingers are their own part so the game can count and wiggle them.
# ---------------------------------------------------------------------------------


def _palm(side):
    m = Meta(res=0.006)
    m.ell((0.0, 0.05, 0.0), (0.045, 0.052, 0.016))  # palm
    m.ell((0.0, 0.0, -0.002), (0.034, 0.03, 0.017))  # heel of the hand
    m.ell((side * 0.03, 0.03, 0.006), (0.016, 0.03, 0.014))  # thenar pad
    for k, x in enumerate((-0.033, -0.011, 0.011, 0.033)):
        m.ball((x, 0.1, 0.0), 0.014)  # knuckles
    # The thumb: two joints reaching out and up from the heel.
    a = Vector((side * 0.04, 0.025, 0.004))
    b = Vector((side * 0.068, 0.06, 0.012))
    c = Vector((side * 0.08, 0.092, 0.016))
    m.cap(a, b, 0.0115)
    m.cap(b, c, 0.0095)
    o = m.mesh()
    # Creases across the palm: life line and heart line, pressed in.
    def crease(p):
        if p.z < 0.004:
            return p
        d1 = abs((p.x - side * 0.01) ** 2 / 0.0016 + (p.y - 0.01) ** 2 / 0.0036 - 1.0)
        d2 = abs(p.y - 0.078 + 0.12 * p.x * side)
        k = 0.002 * (smoothstep(0.12, 0.0, d1) * (p.y < 0.065) + smoothstep(0.004, 0.0, d2) * (abs(p.x) < 0.04))
        return p - Vector((0, 0, k))
    deform(o, crease)
    return o


def hand_palm_r():
    return _palm(1.0), 700, 40


def hand_palm_l():
    return _palm(-1.0), 700, 40


def hand_finger():
    # One finger, rooted at the origin, one unit long along +Y: three segments with knuckle
    # creases, a rounded pad at the tip and a nail on the back (-Z).
    m = Meta(res=0.03)
    pts = [Vector((0, 0, 0)), Vector((0, 0.42, 0.01)), Vector((0, 0.72, 0.02)), Vector((0, 0.92, 0.02))]
    rs = [0.13, 0.115, 0.1]
    for i in range(3):
        m.cap(pts[i], pts[i + 1], rs[i])
    m.ball((0, 0.92, 0.02), 0.095)
    o = m.mesh()
    def joints(p):
        for y in (0.42, 0.72):
            if p.z > 0:
                p = p - Vector((0, 0, 0.015 * smoothstep(0.035, 0.0, abs(p.y - y))))
        return p
    deform(o, joints)
    nail = slab([(-0.065, 0.72), (0.065, 0.72), (0.07, 0.9), (0.0, 0.95), (-0.07, 0.9)], 0.02)
    turned(nail, None, (0, 0, -0.085))
    deform(nail, lambda p: Vector((p.x, p.y, p.z - 0.6 * p.x * p.x)))
    return join(o, nail), 260, 40


def hand_sleeve():
    # A frayed cuff round the wrist, origin at the wrist, reaching back down -Y.
    prof = [(0.03, 0.055), (0.0, 0.06), (-0.12, 0.062), (-0.13, 0.0)]
    def shape(th, y, r, u):
        fray = 0.006 * noise.noise(Vector((math.cos(th) * 4, math.sin(th) * 4, 0.0))) if u < 0.2 else 0.0
        fold = 0.004 * math.sin(th * 7 + y * 30)
        return r + fold, y + (0.01 * max(0.0, math.sin(th * 5)) if u < 0.1 else 0.0), fray
    o = lathe(prof, 20, shape, cap_top=False)
    deform(o, lambda p: Vector((p.x, p.y, p.z * 0.65)))
    return o, 300, 40


# ---------------------------------------------------------------------------------
# Dream walls, one kit per style. Unit size like the primitive they replace (cube: x, y, z
# -0.5..0.5; cylinder: radius 0.5, y -0.5..0.5; roof: a cone's footprint and height).
# ---------------------------------------------------------------------------------


def wall_panel():
    # An office partition: a frame, a fabric inset with a seam, a skirting, a vent grille.
    frame = box((0, 0, 0), (0.5, 0.5, 0.5), 0.02)
    insets = []
    for sz in (-1, 1):
        insets.append(box((0, 0.05, sz * 0.5), (0.44, 0.38, 0.015), 0.01))
        insets.append(box((0, 0.05, sz * 0.515), (0.003, 0.36, 0.004)))
        insets.append(box((0, -0.47, sz * 0.5), (0.5, 0.03, 0.02), 0.005))
        for k in range(4):
            insets.append(box((0.3, 0.38 + k * 0.025, sz * 0.51), (0.1, 0.006, 0.006)))
    return join(frame, *insets), 300, 30


def wall_panel2():
    # A filing wall: three tall drawers with handles and card slots, a cornice on top.
    body = box((0, 0, 0), (0.5, 0.5, 0.5), 0.015)
    det = [box((0, 0.49, 0), (0.52, 0.02, 0.52), 0.01)]
    for sz in (-1, 1):
        for k in range(3):
            y = -0.32 + k * 0.32
            det.append(box((0, y, sz * 0.5), (0.45, 0.14, 0.012), 0.008))
            det.append(box((0, y + 0.02, sz * 0.515), (0.08, 0.012, 0.012), 0.004))
            det.append(box((0, y + 0.08, sz * 0.512), (0.06, 0.025, 0.004)))
    return join(body, *det), 360, 30


def wall_column():
    # A broken fluted column, unit cylinder: a moulded base, flutes, a cracked-off top.
    prof = [(0.5, 0.0), (0.5, 0.36), (0.46, 0.4), (-0.4, 0.42), (-0.43, 0.48), (-0.47, 0.5), (-0.5, 0.5), (-0.5, 0.0)]

    def shape(th, y, r, u):
        flute = 1.0 - 0.06 * max(0.0, math.cos(th * 16)) ** 2 * smoothstep(-0.38, -0.3, y)
        top = y
        if y > 0.45:
            top = y - 0.12 * (noise.noise(Vector((math.cos(th) * 1.5, math.sin(th) * 1.5, 0.0))) + 0.5)
        return r * flute, top, 0.0

    o = lathe(prof, 48, shape)
    lumps(o, 0.012, 5.0, 2.0)
    return o, 600, 30


def wall_capstone():
    # A cracked capstone, unit box: chamfered, split across with one corner broken away.
    o = box((0, 0, 0), (0.5, 0.5, 0.5), 0.06)
    remesh(o, 0.04)
    def f(p):
        crack = 0.05 * smoothstep(0.04, 0.0, abs(p.x - 0.1 - 0.2 * math.sin(p.z * 4)))
        q = p - Vector((0, crack * (p.y > 0.3), 0))
        if p.x > 0.3 and p.z > 0.3:
            q = q - Vector((0.08, 0.1, 0.08)) * smoothstep(0.3, 0.5, min(p.x, p.z))
        return q
    deform(o, f)
    lumps(o, 0.015, 6.0, 3.0)
    return o, 300, 30


def wall_gumdrop():
    # A soft squashed gumdrop, unit sphere-ish: sugar-crust lumps, a pinched waist at the
    # floor, a dimple on top.
    prof = [(0.5, 0.0), (0.48, 0.2), (0.4, 0.36), (0.2, 0.47), (-0.1, 0.5), (-0.35, 0.47), (-0.45, 0.4), (-0.5, 0.33), (-0.5, 0.0)]
    o = lathe(prof, 32, lambda th, y, r, u: (r * (1 + 0.04 * math.sin(th * 5 + y * 3)), y - (0.03 if r < 0.05 and y > 0 else 0.0), 0.0))
    remesh(o, 0.03)
    lumps(o, 0.02, 9.0, 4.0)
    smooth(o, 0.3, 1)
    return o, 500, 60


def wall_house():
    # A little timber house, unit box: posts and a beam frame, paper window panes, a
    # sliding door on the front, raised on a stone footing.
    body = box((0, 0.02, 0), (0.46, 0.48, 0.46), 0.01)
    det = [box((0, -0.47, 0), (0.5, 0.04, 0.5), 0.02)]
    for sx in (-1, 1):
        for sz in (-1, 1):
            det.append(box((sx * 0.47, 0.02, sz * 0.47), (0.035, 0.5, 0.035), 0.008))
    for y in (0.46, -0.05):
        for sz in (-1, 1):
            det.append(box((0, y, sz * 0.47), (0.5, 0.025, 0.03), 0.006))
            det.append(box((sz * 0.47, y, 0), (0.03, 0.025, 0.5), 0.006))
    for sz in (-1, 1):
        for x in (-0.22, 0.22):
            det.append(box((x, 0.2, sz * 0.465), (0.13, 0.16, 0.01)))
            det.append(box((x, 0.2, sz * 0.48), (0.003, 0.16, 0.006)))
            det.append(box((x, 0.2, sz * 0.48), (0.13, 0.003, 0.006)))
    det.append(box((0.0, -0.22, 0.47), (0.16, 0.24, 0.015), 0.005))
    return join(body, *det), 500, 30


def wall_roof():
    # A curled roof, a cone's footprint (radius 0.5, y -0.5..0.5): four hipped faces whose
    # eaves flick up at the corners, tiles in ridges, a little cap.
    segs = 32
    rows = []
    for i, (y, r) in enumerate([(0.5, 0.02), (0.35, 0.16), (0.1, 0.3), (-0.2, 0.42), (-0.42, 0.5), (-0.5, 0.5)]):
        row = []
        for j in range(segs):
            th = j / segs * TAU
            sq = 1.0 / max(abs(math.cos(th)), abs(math.sin(th)))  # squared-off footprint
            rr = r * (0.75 + 0.25 * sq) * 0.82
            lift = 0.08 * (abs(math.sin(th * 2)) ** 4) * (i >= 4)
            ridge = 0.008 * math.sin(th * 28) * (0 < i < 5)
            row.append(Vector((math.sin(th) * (rr + ridge), y + lift, math.cos(th) * (rr + ridge))))
        rows.append(row)
    o = grid_mesh(rows, True, Vector((0, 0.5, 0)), Vector((0, -0.45, 0)))
    cap = lathe([(0.62, 0.0), (0.58, 0.04), (0.5, 0.05), (0.48, 0.0)], 8)
    return join(o, cap), 400, 30


def wall_twist():
    # A corkscrew pillar, unit box: a square shaft wrung half a turn, with grooves spiralling
    # round its faces.
    o = box((0, 0, 0), (0.42, 0.5, 0.42), 0.06, segs=2)
    remesh(o, 0.03)
    def f(p):
        a = p.y * math.pi * 0.9
        c, s = math.cos(a), math.sin(a)
        q = Vector((p.x * c - p.z * s, p.y, p.x * s + p.z * c))
        bulge = 1.0 + 0.12 * math.cos(p.y * math.pi * 2)
        return Vector((q.x * bulge, q.y, q.z * bulge))
    deform(o, f)
    lumps(o, 0.01, 8.0, 1.0)
    return o, 500, 35


# ---------------------------------------------------------------------------------
# Trees and plants. Origin at the foot, metres.
# ---------------------------------------------------------------------------------


def tree_trunk():
    # A twisting trunk rising 3.1 m, branches reaching out to hold the canopy pads at
    # y 2.9, 3.65 and 4.4, roots gripping the ground.
    pts = []
    for i in range(14):
        u = i / 13
        pts.append((0.25 * math.sin(u * 5.0), u * 4.3, 0.25 * math.cos(u * 5.0) - 0.25))
    parts = [sweep(pts, lambda u: 0.3 - 0.22 * u, 8)]
    for k, (y, a, L) in enumerate(((2.85, 0.5, 1.0), (3.55, 2.6, 0.8), (3.2, 4.4, 0.9), (4.1, 1.4, 0.55))):
        c = Vector(pts[int(y / 4.3 * 13)])
        tip = c + Vector((math.sin(a) * L, 0.25, math.cos(a) * L))
        mid = (c + tip) * 0.5 + Vector((0, 0.15, 0))
        parts.append(sweep([c, mid, tip], lambda u: 0.12 - 0.08 * u, 6))
    for a in (0.4, 1.9, 3.3, 4.8):
        parts.append(sweep([(0, 0.5, -0.25), (math.sin(a) * 0.45, 0.12, math.cos(a) * 0.45 - 0.25), (math.sin(a) * 0.75, -0.03, math.cos(a) * 0.75 - 0.25)], lambda u: 0.15 - 0.11 * u, 5))
    o = join(*parts)
    lumps(o, 0.025, 3.5, 2.0)
    return o, 500, 30


def tree_pad():
    # A canopy pad, unit disc (radius 0.5, y -0.5..0.5 squashed by the game): lobed, puffed
    # on top, flat underneath, like a cloud of leaves.
    m = Meta(res=0.035)
    m.ell((0, 0.05, 0), (0.42, 0.25, 0.42))
    for k in range(7):
        a = k / 7 * TAU + 0.3
        m.ell((math.sin(a) * 0.3, 0.0 + 0.08 * math.sin(k * 2.1), math.cos(a) * 0.3), (0.2, 0.22, 0.2))
    o = m.mesh()
    deform(o, lambda p: Vector((p.x, max(p.y, -0.15) + 0.1 * (p.y < -0.12) * 0, p.z)))
    lumps(o, 0.04, 5.0, 9.0)
    return o, 400, 40


def tree_crystal():
    # A crystal tree: a trunk of stacked faceted nodes rising 3 m, kinked at each joint,
    # with a cluster of points where the crown springs from.
    parts = []
    y = 0.0
    x = 0.0
    for k in range(5):
        h = 0.75 - k * 0.08
        r = 0.26 - k * 0.03
        node = lathe([(h, 0.0), (h * 0.8, r * 0.7), (h * 0.5, r), (h * 0.15, r * 0.8), (0.0, r * 0.5)], 6, cap_bottom=True)
        turned(node, rot_z(0.08 * (1 if k % 2 else -1)), (x, y, 0))
        parts.append(node)
        y += h * 0.92
        x += 0.06 * (1 if k % 2 else -1)
    for k in range(5):
        a = k / 5 * TAU
        parts.append(cone((x, y - 0.1, 0), (x + math.sin(a) * 0.45, y + 0.45, math.cos(a) * 0.45), 0.09, 5))
    return join(*parts), 300, 20


def tree_blade():
    # A leaf blade, rooted at the origin and reaching one unit up +Y, folded down its spine
    # and curving outward (+Z) at the tip.
    rows = []
    n = 10
    for i in range(n):
        u = i / (n - 1)
        half = 0.22 * math.sin(math.pi * min(1.0, 0.1 + u * 0.95)) ** 0.7 + 0.01
        z = 0.35 * u * u
        rows.append([Vector((s * half, u, z + 0.08 * abs(s) * half / 0.22)) for s in (-1, -0.5, 0, 0.5, 1)])
    bm = bmesh.new()
    top = [[bm.verts.new(p + Vector((0, 0, 0.01))) for p in r] for r in rows]
    bot = [[bm.verts.new(p - Vector((0, 0, 0.01))) for p in r] for r in rows]
    for i in range(n - 1):
        for j in range(4):
            bm.faces.new((top[i][j], top[i][j + 1], top[i + 1][j + 1], top[i + 1][j]))
            bm.faces.new((bot[i][j], bot[i + 1][j], bot[i + 1][j + 1], bot[i][j + 1]))
    for i in range(n - 1):
        for j in (0, 4):
            bm.faces.new((top[i][j], top[i + 1][j], bot[i + 1][j], bot[i][j]))
    for j in range(4):
        bm.faces.new((top[-1][j], bot[-1][j], bot[-1][j + 1], top[-1][j + 1]))
        bm.faces.new((top[0][j], top[0][j + 1], bot[0][j + 1], bot[0][j]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    return from_bmesh(bm), 160, 30


def reeds():
    # A clump of reeds about a metre tall: blades fanning out, two seed heads.
    parts = []
    for k in range(9):
        a = k * 2.4
        lean = 0.15 + 0.1 * (k % 3)
        h = 0.7 + 0.12 * ((k * 5) % 4)
        base = Vector((math.sin(a) * 0.06, 0, math.cos(a) * 0.06))
        tip = base + Vector((math.sin(a) * lean, h, math.cos(a) * lean))
        mid = (base + tip) * 0.5 + Vector((0, 0.05, 0))
        parts.append(sweep([base, mid, tip], lambda u: 0.022 * (1 - u) + 0.003, 4))
    for a in (0.8, 3.6):
        stem = sweep([(0, 0, 0), (math.sin(a) * 0.1, 0.7, math.cos(a) * 0.1), (math.sin(a) * 0.15, 1.15, math.cos(a) * 0.15)], lambda u: 0.01, 4)
        head = Meta(res=0.02).cap((math.sin(a) * 0.15, 1.08, math.cos(a) * 0.15), (math.sin(a) * 0.17, 1.3, math.cos(a) * 0.17), 0.035).mesh()
        parts += [stem, head]
    return join(*parts), 300, 30


def mushrooms():
    # A cluster of toadstools, the tallest about 0.5 m: domed caps with a lip, gills under,
    # stout stems, spots raised on the caps.
    parts = []
    for k, (x, z, h, r) in enumerate(((0.0, 0.0, 0.5, 0.22), (0.22, 0.12, 0.3, 0.14), (-0.18, 0.15, 0.22, 0.1), (0.05, -0.22, 0.35, 0.15))):
        stem = lathe([(h, 0.0), (h, r * 0.3), (h * 0.5, r * 0.25), (0.02, r * 0.35), (0.0, r * 0.38), (0.0, 0.0)], 10)
        cap = lathe([(h + r * 0.75, 0.0), (h + r * 0.7, r * 0.35), (h + r * 0.45, r * 0.8), (h + r * 0.12, r), (h, r * 0.98), (h + r * 0.08, r * 0.3), (h + r * 0.08, 0.0)], 14)
        for s in range(4):
            a = s * 1.6 + k
            sp = Meta(res=0.015).ball((math.sin(a) * r * 0.55, h + r * 0.62, math.cos(a) * r * 0.55), r * 0.12).mesh()
            parts.append(sp)
        tilt = rot_z(0.12 * (k - 1.5))
        m = join(stem, cap)
        turned(m, tilt, (x, 0, z))
        parts.append(m)
    return join(*parts), 500, 35


BATCH2 = {
    "HandPalmR": hand_palm_r,
    "HandPalmL": hand_palm_l,
    "HandFinger": hand_finger,
    "HandSleeve": hand_sleeve,
    "WallPanel": wall_panel,
    "WallPanel2": wall_panel2,
    "WallColumn": wall_column,
    "WallCapstone": wall_capstone,
    "WallGumdrop": wall_gumdrop,
    "WallHouse": wall_house,
    "WallRoof": wall_roof,
    "WallTwist": wall_twist,
    "TreeTrunk": tree_trunk,
    "TreePad": tree_pad,
    "TreeCrystal": tree_crystal,
    "TreeBlade": tree_blade,
    "Reeds": reeds,
    "Mushrooms": mushrooms,
}


# ---------------------------------------------------------------------------------
# Other dreamers (meet.rs): shoulders, arms, hands, the tools of their trades and the
# weights they carry. Props have their origin at the grip, +Z the way the person faces.
# ---------------------------------------------------------------------------------


def person_mantle():
    # A shawl over the shoulders, unit sphere space (the game scales it like the old
    # sphere): a soft collar, folds falling front and back.
    prof = [(0.5, 0.0), (0.48, 0.12), (0.4, 0.22), (0.3, 0.38), (0.1, 0.48), (-0.15, 0.5), (-0.35, 0.47), (-0.5, 0.42)]
    def shape(th, y, r, u):
        fold = 0.03 * math.sin(th * 9) * smoothstep(0.0, -0.4, y)
        hem = -0.06 * (0.5 + 0.5 * math.cos(th * 2)) if u > 0.95 else 0.0
        return r + fold, y + hem, 0.0
    o = lathe(prof, 28, shape, cap_bottom=False)
    collar = tube_ring(0.16, 0.06, 0.47, 6, 16)
    return join(o, collar), 360, 40


def person_arm():
    # A sleeved arm, unit like a limb cylinder (y -0.5 at the shoulder to 0.5 at the wrist,
    # radius 0.5): a puffed upper sleeve, an elbow crease, a flared cuff.
    prof = [(-0.5, 0.0), (-0.5, 0.42), (-0.3, 0.5), (-0.05, 0.42), (0.02, 0.36), (0.1, 0.4), (0.35, 0.45), (0.46, 0.6), (0.5, 0.62), (0.5, 0.0)]
    o = lathe([(y, r) for y, r in reversed(prof)], 10, lambda th, y, r, u: (r * (1 + 0.06 * math.sin(th * 5 + y * 6)), y, 0.0))
    return o, 220, 40


def person_hand():
    # A relaxed hand, about a fist's size (unit 1 = the old 0.17 sphere): a mitten-like
    # palm, curled fingers, a thumb.
    m = Meta(res=0.05)
    m.ell((0, 0.05, 0), (0.32, 0.38, 0.2))
    for k, x in enumerate((-0.2, -0.07, 0.07, 0.2)):
        m.cap((x, 0.35, 0.02), (x * 1.05, 0.6, 0.15), 0.09)
        m.cap((x * 1.05, 0.6, 0.15), (x * 1.05, 0.55, 0.3), 0.08)
    m.cap((0.28, 0.0, 0.08), (0.42, 0.3, 0.2), 0.1)
    o = m.mesh()
    turned(o, rot_x(math.pi), (0, 0, 0))  # fingers hang down
    return o, 260, 40


def prop_lantern():
    # A hand lantern: a ring handle, a pierced cap, four posts and a base; glass is PropLanternGlass.
    handle = tube_ring(0.06, 0.012, 0.0, 5, 14)
    turned(handle, rot_z(math.pi / 2), (0, 0.0, 0))
    cap = lathe([(-0.05, 0.0), (-0.07, 0.06), (-0.11, 0.13), (-0.13, 0.13), (-0.13, 0.0)], 8)
    posts = [rod((math.sin(a) * 0.1, -0.13, math.cos(a) * 0.1), (math.sin(a) * 0.1, -0.4, math.cos(a) * 0.1), 0.012, 4) for a in (0.785, 2.356, 3.927, 5.498)]
    base = lathe([(-0.4, 0.13), (-0.43, 0.13), (-0.45, 0.1), (-0.45, 0.0)], 8)
    return join(handle, cap, *posts, base), 260, 30


def prop_lantern_glass():
    g = lathe([(-0.13, 0.0), (-0.14, 0.08), (-0.27, 0.11), (-0.39, 0.08), (-0.4, 0.0)], 8)
    return g, 60, 30


def prop_book():
    # An open book held flat in one hand, its pages fanned a little.
    cover = box((0, 0.0, 0.1), (0.2, 0.012, 0.15), 0.006)
    deform(cover, lambda p: Vector((p.x, p.y - 0.12 * p.x * p.x + 0.0, p.z)))
    pages = []
    for sd in (-1, 1):
        pg = box((sd * 0.09, 0.025, 0.1), (0.085, 0.015, 0.14), 0.004)
        deform(pg, lambda p, sd=sd: Vector((p.x, p.y + 0.05 * (1 - (abs(p.x) - 0.09) ** 2 / 0.008) * 0.3, p.z)))
        pages.append(pg)
    ribbon = box((0.02, 0.0, -0.08), (0.006, 0.001, 0.06))
    return join(cover, *pages, ribbon), 140, 30


def prop_tray():
    # A round tray with a raised lip, a teapot and a cup on it.
    tray = lathe([(0.03, 0.0), (0.03, 0.34), (0.06, 0.36), (0.05, 0.37), (0.0, 0.35), (0.0, 0.0)], 20)
    pot = lathe([(0.32, 0.0), (0.3, 0.03), (0.26, 0.05), (0.22, 0.1), (0.14, 0.12), (0.06, 0.08), (0.03, 0.0)], 12)
    spout = sweep([(0.1, 0.1, 0.0), (0.18, 0.15, 0.0), (0.22, 0.22, 0.0)], lambda u: 0.022 - 0.01 * u, 5)
    handle = tube_ring(0.05, 0.01, 0.0, 4, 10)
    turned(handle, rot_x(math.pi / 2), (-0.13, 0.17, 0))
    teapot = join(pot, spout, handle)
    turned(teapot, None, (-0.08, 0.0, 0.05))
    cup = lathe([(0.12, 0.045), (0.04, 0.035), (0.03, 0.02), (0.03, 0.0)], 10, cap_top=False)
    turned(cup, None, (0.18, 0, -0.1))
    return join(tray, teapot, cup), 300, 35


def prop_wrench():
    # A big adjustable spanner, held at the middle: handle down, jaws up.
    handle = box((0, -0.05, 0), (0.025, 0.3, 0.012), 0.008)
    head = slab([(-0.08, 0.22), (0.07, 0.22), (0.09, 0.3), (0.04, 0.38), (0.02, 0.32), (-0.02, 0.32), (-0.04, 0.38), (-0.09, 0.3)], 0.03)
    eye = Meta(res=0.012).ball((0, -0.32, 0), 0.035).mesh()
    knurl = sweep([(0, 0.2, 0.02), (0, 0.2, -0.02)], lambda u: 0.018, 8)
    return join(handle, head, eye, knurl), 140, 30


def prop_stems():
    # Three flower stems with leaves, bunched in the hand; the blooms are PropBloom.
    parts = []
    for k in range(3):
        o = (k - 1) * 0.1
        parts.append(sweep([(0, -0.08, 0), (o * 0.5, 0.25, 0.01), (o * 2.0, 0.5, 0.0)], lambda u: 0.012, 4))
        leaf = slab([(0.0, 0.0), (0.06, 0.04), (0.1, 0.0), (0.06, -0.02)], 0.006)
        turned(leaf, rot_z(0.4 * (1 if k % 2 else -1)), (o * 0.8, 0.22 + k * 0.03, 0.0))
        parts.append(leaf)
    wrap = lathe([(0.08, 0.07), (0.0, 0.05), (-0.1, 0.03), (-0.12, 0.0)], 8, cap_top=False)
    return join(*parts, wrap), 160, 30


def prop_bloom():
    # One bloom, centred: five round petals round a domed heart.
    parts = [Meta(res=0.02).ell((0, 0.02, 0), (0.05, 0.035, 0.05)).mesh()]
    for k in range(5):
        a = k / 5 * TAU
        p = Meta(res=0.02).ell((math.sin(a) * 0.07, 0.0, math.cos(a) * 0.07), (0.05, 0.015, 0.05)).mesh()
        parts.append(p)
    return join(*parts), 160, 40


def prop_satchel():
    # A leather satchel hanging at the hip: a flap with a buckle, a gusset, stitching.
    body = box((0, 0, 0), (0.09, 0.2, 0.24), 0.04, segs=2)
    flap = box((0.1, 0.08, 0), (0.012, 0.14, 0.235), 0.01)
    deform(flap, lambda p: Vector((p.x + 0.04 * (0.2 - p.y) ** 2, p.y, p.z)))
    buckle = box((0.115, -0.04, 0), (0.008, 0.035, 0.03), 0.004)
    return join(body, flap, buckle), 160, 30


def prop_headset():
    # Headphones and a mic boom, sized for the person's head, origin at the head centre.
    band = sweep([(math.sin(a) * 0.3, 0.05 + math.cos(a) * 0.3, 0) for a in [i / 12 * math.pi - math.pi / 2 for i in range(13)]], lambda u: 0.025, 6, tip=False, base=False)
    cups = []
    for sd in (-1, 1):
        c = lathe([(0.04, 0.0), (0.04, 0.1), (0.02, 0.12), (-0.04, 0.12), (-0.04, 0.0)], 12)
        turned(c, rot_z(math.pi / 2), (sd * 0.3, 0.0, 0))
        cups.append(c)
    boom = sweep([(-0.3, -0.02, 0.05), (-0.25, -0.12, 0.18), (-0.12, -0.14, 0.22)], lambda u: 0.012, 5)
    return join(band, *cups, boom), 280, 30


def prop_clipboard():
    # A clipboard with a sheaf of paper and a sprung clip.
    board = box((0, 0, 0), (0.17, 0.23, 0.008), 0.006)
    paper = box((0, -0.02, 0.012), (0.15, 0.2, 0.003))
    deform(paper, lambda p: Vector((p.x, p.y, p.z + (0.02 * (p.y + 0.2) ** 2 if p.x > 0.1 else 0.0))))
    clip = box((0, 0.21, 0.02), (0.06, 0.025, 0.012), 0.006)
    lines = [box((-0.02, 0.12 - k * 0.04, 0.016), (0.11 - 0.02 * (k % 3), 0.004, 0.001)) for k in range(7)]
    return join(board, paper, clip, *lines), 160, 30


def prop_bucket():
    # A tin bucket hanging from a wire bail, a little dented, a rag over the rim.
    body = lathe([(-0.15, 0.18), (-0.15, 0.16), (-0.45, 0.13), (-0.47, 0.13), (-0.47, 0.0)], 16, cap_top=False)
    rims = [tube_ring(0.175, 0.012, -0.15, 4, 16), tube_ring(0.15, 0.008, -0.3, 4, 16)]
    bail = sweep([(math.sin(a) * 0.18, -0.15 + math.cos(a) * 0.15, 0) for a in [i / 10 * math.pi - math.pi / 2 for i in range(11)]], lambda u: 0.008, 4, tip=False, base=False)
    rag = box((0.12, -0.16, 0.04), (0.06, 0.01, 0.06), 0.005)
    deform(rag, lambda p: Vector((p.x, p.y - 0.4 * max(0.0, p.x - 0.15), p.z)))
    o = join(body, *rims, bail, rag)
    deform(o, lambda p: p - Vector((0.012 * math.exp(-((p.z - 0.13) ** 2 + (p.y + 0.35) ** 2) * 80), 0, 0)))
    return o, 300, 30


def prop_violin():
    # A fiddle held at the neck, body hanging below: waisted body, f-holes, scroll.
    m = Meta(res=0.02)
    m.ell((0, -0.25, 0), (0.12, 0.1, 0.035))
    m.ell((0, -0.05, 0), (0.1, 0.08, 0.035))
    for sd in (-1, 1):
        m.ball((sd * 0.12, -0.15, 0), 0.05, neg=True)
    body = m.mesh()
    neck = box((0, 0.17, 0.01), (0.018, 0.17, 0.012), 0.006)
    scroll = tube_ring(0.025, 0.012, 0.0, 4, 10)
    turned(scroll, rot_z(math.pi / 2), (0, 0.36, 0.01))
    bridge = box((0, -0.17, 0.04), (0.035, 0.012, 0.004))
    return join(body, neck, scroll, bridge), 300, 35


def prop_brush():
    # A long paintbrush, the handle tapering to a tip; the bristles are PropBrushTip.
    h = lathe([(0.45, 0.0), (0.44, 0.012), (0.2, 0.018), (-0.18, 0.012), (-0.2, 0.0)], 6)
    ferrule = lathe([(0.52, 0.0), (0.52, 0.022), (0.44, 0.02), (0.44, 0.0)], 8)
    return join(h, ferrule), 80, 30


def prop_brush_tip():
    return lathe([(0.0, 0.0), (0.0, 0.03), (0.06, 0.035), (0.14, 0.015), (0.18, 0.0)], 8), 50, 40


def prop_stone():
    # A worn stone, pierced for a cord (guilt).
    m = Meta(res=0.03)
    m.ell((0, 0, 0), (0.5, 0.38, 0.33))
    m.ell((0.15, 0.12, 0.1), (0.25, 0.2, 0.2))
    m.ball((0, 0.22, 0), 0.07, neg=True)
    o = m.mesh()
    lumps(o, 0.04, 4.0, 8.0)
    return o, 200, 30


def prop_stack_book():
    # One book of a teetering stack (pressure): spine, boards, a page block.
    o = box((0, 0, 0), (0.5, 0.5, 0.5), 0.05)
    pages = box((0.04, 0, 0), (0.48, 0.38, 0.48))
    for v in pages.data.vertices:
        v.co.x += 0.03
    return join(o, pages), 60, 30


def prop_glass():
    # A wine glass of light (loneliness), unit height: a bowl, a stem, a foot.
    return lathe([(0.5, 0.0), (0.5, 0.28), (0.3, 0.26), (0.12, 0.12), (0.06, 0.03), (-0.4, 0.03), (-0.48, 0.2), (-0.5, 0.22), (-0.5, 0.0)], 14, cap_top=False), 120, 40


def prop_moon():
    # A thin crescent moon (insomnia), unit across, flat-sided.
    pts = []
    for i in range(17):
        a = -math.pi / 2 + i / 16 * math.pi
        pts.append((math.cos(a) * 0.5, math.sin(a) * 0.5))
    for i in range(16, -1, -1):
        a = -math.pi / 2 + i / 16 * math.pi
        pts.append((math.cos(a) * 0.3 + 0.04, math.sin(a) * 0.42))
    o = slab([(x - 0.15, y) for x, y in pts], 0.08, 0.02)
    return o, 160, 30


def prop_heart_half():
    # The left half of a split heart-gem (heartbreak), faceted, a jagged break down x 0.
    pts = [(0.0, -0.5), (-0.28, -0.15), (-0.45, 0.15), (-0.4, 0.38), (-0.22, 0.48), (-0.05, 0.38), (0.0, 0.3), (0.04, 0.15), (-0.03, 0.0), (0.04, -0.2)]
    o = slab(pts, 0.25, 0.08)
    return o, 80, 15


# ---------------------------------------------------------------------------------
# The shadow you: a hooded figure with smeared, trailing edges, no face. Origin at the
# feet, about 1.9 m, facing +Z.
# ---------------------------------------------------------------------------------


def shadow_body():
    prof = [(1.95, 0.0), (1.9, 0.12), (1.75, 0.2), (1.55, 0.22), (1.45, 0.17), (1.35, 0.26), (1.0, 0.32), (0.5, 0.4), (0.15, 0.47), (0.0, 0.5)]
    def shape(th, y, r, u):
        smear = 0.0
        if y < 0.45:
            smear = 0.12 * max(0.0, noise.noise(Vector((math.cos(th) * 3, math.sin(th) * 3, 0.0))) + 0.2)
        hood = 0.05 if (y > 1.5 and math.cos(th) > 0.6) else 0.0
        y2 = y - smear * (1.0 if y < 0.2 else 0.0) * 1.5
        return r + smear * 0.4, y2, -hood
    body = lathe(prof, 24, shape, cap_bottom=False)
    # The face: a dark hollow in the hood.
    face = Meta(res=0.03).ell((0, 1.62, 0.12), (0.13, 0.16, 0.06)).mesh()
    arms = []
    for sd in (-1, 1):
        path = [(sd * 0.3, 1.38, 0.0), (sd * 0.4, 1.0, 0.08), (sd * 0.42, 0.65, 0.12), (sd * 0.4, 0.35, 0.1), (sd * 0.38, 0.12, 0.06)]
        arms.append(sweep(path, lambda u: 0.09 * (1 - u) ** 1.4 + 0.008, 6))
    o = join(body, face, *arms)
    lumps(o, 0.02, 4.0, 3.0)
    return o, 700, 40


# ---------------------------------------------------------------------------------
# Far sky pieces: silhouette first, very light. Origin at the centre, unit size.
# ---------------------------------------------------------------------------------


def sky_cottage():
    # A cottage (drawn upside down in the sky): walls with windows, a door, a chimney, and
    # the patch of garden it stood on with a fence and a tree.
    walls = box((0, 0.0, 0), (0.5, 0.35, 0.4), 0.02)
    wins = [box((x, 0.05, 0.41), (0.1, 0.1, 0.01)) for x in (-0.28, 0.28)] + [box((0, -0.12, 0.41), (0.09, 0.22, 0.01))]
    chim = box((0.3, 0.6, -0.1), (0.07, 0.2, 0.07), 0.01)
    ground = lathe([(-0.33, 0.0), (-0.33, 0.85), (-0.4, 0.8), (-0.55, 0.5), (-0.7, 0.0)], 10)
    fence = [rod((math.sin(a) * 0.78, -0.33, math.cos(a) * 0.78), (math.sin(a) * 0.78, -0.18, math.cos(a) * 0.78), 0.015, 4) for a in [i / 14 * TAU for i in range(14)]]
    tree = Meta(res=0.05).ball((-0.6, -0.05, 0.3), 0.18).cap((-0.6, -0.33, 0.3), (-0.6, -0.1, 0.3), 0.04).mesh()
    return join(walls, *wins, chim, ground, *fence, tree), 400, 30


def sky_cottage_roof():
    o = slab([(-0.6, 0.35), (0.6, 0.35), (0.0, 0.8)], 0.95, 0.02)
    deform(o, lambda p: Vector((p.x, p.y - 0.04 * math.sin(p.z * 3) ** 2, p.z)))
    return o, 60, 30


def sky_arch():
    # A ruined arch: two worn piers and half a voussoir arc, a fallen block at its foot.
    piers = [box((sx * 0.35, -0.2, 0), (0.1, 0.3, 0.1), 0.02) for sx in (-1, 1)]
    arc = []
    for i in range(6):
        a = math.pi - i / 9 * math.pi
        arc.append(box((math.cos(a) * 0.35, 0.1 + math.sin(a) * 0.32, 0), (0.08, 0.05, 0.1), 0.01, rot_z(a - math.pi / 2)))
    fallen = box((0.15, -0.46, 0.25), (0.08, 0.05, 0.1), 0.01, rot_y(0.6))
    o = join(*piers, *arc, fallen)
    lumps(o, 0.012, 6.0, 5.0)
    return o, 300, 30


def sky_spire():
    # A tall eroded rock needle, unit like a cone (y -0.5..0.5): ledges, a lean, a notch.
    prof = [(0.5, 0.0), (0.38, 0.06), (0.3, 0.1), (0.22, 0.09), (0.1, 0.16), (-0.05, 0.2), (-0.25, 0.28), (-0.4, 0.4), (-0.5, 0.45), (-0.5, 0.0)]
    o = lathe(prof, 10, lambda th, y, r, u: (r * (1 + 0.25 * noise.noise(Vector((math.cos(th) * 2, math.sin(th) * 2, y * 4)))), y, 0.06 * (y + 0.5) ** 2))
    return o, 160, 25


def balloon_toy():
    # A toy balloon, unit: a teardrop with a tied knot and a highlight dimple.
    prof = [(0.5, 0.0), (0.46, 0.22), (0.36, 0.38), (0.2, 0.45), (0.0, 0.42), (-0.2, 0.32), (-0.36, 0.15), (-0.42, 0.05), (-0.46, 0.04), (-0.5, 0.06), (-0.52, 0.0)]
    return lathe(prof, 16), 220, 60


def sky_lantern():
    # A paper lantern, unit: a ribbed, bellied paper body (the glowing part).
    prof = [(0.38, 0.0), (0.38, 0.18), (0.3, 0.38), (0.1, 0.48), (-0.1, 0.48), (-0.3, 0.38), (-0.38, 0.18), (-0.38, 0.0)]
    o = lathe(prof, 20, lambda th, y, r, u: (r * (1 - 0.04 * (abs(math.sin(th * 6)) ** 8)), y + 0.015 * math.sin(th * 6) * 0, 0.0))
    deform(o, lambda p: Vector((p.x, p.y + 0.01 * math.sin(p.y * 60), p.z)))
    return o, 300, 60


def sky_lantern_frame():
    # Its dark caps, ribs and hanging cord and tassel.
    caps = [lathe([(y0 + 0.06, 0.0), (y0 + 0.06, 0.22), (y0, 0.24), (y0, 0.0)], 12) for y0 in (0.36, -0.42)]
    ribs = [tube_ring(0.5 * math.cos(math.asin(min(0.95, abs(y) / 0.5))) * 0.98 + 0.004, 0.008, y, 4, 20) for y in (-0.25, 0.0, 0.25)]
    cord = rod((0, 0.42, 0), (0, 0.75, 0), 0.01)
    tassel = lathe([(-0.42, 0.0), (-0.45, 0.03), (-0.7, 0.05), (-0.72, 0.0)], 8)
    return join(*caps, *ribs, cord, tassel), 320, 30


def sky_spirit():
    # A drifting spirit, unit: a veiled body narrowing to a wisp, long sleeves hanging, a
    # small mask of a face.
    prof = [(0.5, 0.0), (0.46, 0.1), (0.36, 0.17), (0.2, 0.22), (0.0, 0.28), (-0.2, 0.3), (-0.35, 0.22), (-0.45, 0.1), (-0.5, 0.0)]
    body = lathe(prof, 16, lambda th, y, r, u: (r * (1 + (0.15 * math.sin(th * 3 + y * 5) if y < -0.1 else 0.0)), y, 0.0))
    deform(body, lambda p: Vector((p.x + 0.12 * min(0.0, p.y + 0.1) ** 2 * 3, p.y, p.z)))
    sleeves = [sweep([(sd * 0.22, 0.15, 0.0), (sd * 0.34, -0.05, 0.05), (sd * 0.3, -0.3, 0.08)], lambda u: 0.05 + 0.05 * u, 6) for sd in (-1, 1)]
    mask = Meta(res=0.02).ell((0, 0.32, 0.17), (0.07, 0.09, 0.03)).mesh()
    return join(body, *sleeves, mask), 300, 40


BATCH3 = {
    "PersonMantle": person_mantle,
    "PersonArm": person_arm,
    "PersonHand": person_hand,
    "PropLantern": prop_lantern,
    "PropLanternGlass": prop_lantern_glass,
    "PropBook": prop_book,
    "PropTray": prop_tray,
    "PropWrench": prop_wrench,
    "PropStems": prop_stems,
    "PropBloom": prop_bloom,
    "PropSatchel": prop_satchel,
    "PropHeadset": prop_headset,
    "PropClipboard": prop_clipboard,
    "PropBucket": prop_bucket,
    "PropViolin": prop_violin,
    "PropBrush": prop_brush,
    "PropBrushTip": prop_brush_tip,
    "PropStone": prop_stone,
    "PropStackBook": prop_stack_book,
    "PropGlass": prop_glass,
    "PropMoon": prop_moon,
    "PropHeartHalf": prop_heart_half,
    "ShadowBody": shadow_body,
    "SkyCottage": sky_cottage,
    "SkyCottageRoof": sky_cottage_roof,
    "SkyArch": sky_arch,
    "SkySpire": sky_spire,
    "BalloonToy": balloon_toy,
    "SkyLantern": sky_lantern,
    "SkyLanternFrame": sky_lantern_frame,
    "SkySpirit": sky_spirit,
}


# ---------------------------------------------------------------------------------
# Pickups and markers. Metres unless noted; origin at the centre.
# ---------------------------------------------------------------------------------


def pick_shard():
    # The dream shard, unit like a cube: a long faceted crystal, a smaller one grown out of
    # its side, chipped facets.
    main = lathe([(0.5, 0.0), (0.32, 0.22), (-0.3, 0.24), (-0.5, 0.0)], 6)
    side = lathe([(0.25, 0.0), (0.12, 0.1), (-0.15, 0.11), (-0.25, 0.0)], 5)
    turned(side, rot_z(0.7), (0.18, -0.08, 0.04))
    return join(main, side), 120, 15


def pick_cage():
    # A wrought cage for the sealed shard, unit 1 across: hoops and bars with curled tips,
    # a ring on top to hang from.
    parts = [tube_ring(0.45, 0.025, y, 5, 20) for y in (-0.5, 0.0, 0.5)]
    for k in range(6):
        a = k / 6 * TAU
        path = [(math.sin(a) * 0.45, -0.55, math.cos(a) * 0.45), (math.sin(a) * 0.5, 0.0, math.cos(a) * 0.5), (math.sin(a) * 0.45, 0.55, math.cos(a) * 0.45), (math.sin(a) * 0.3, 0.7, math.cos(a) * 0.3), (math.sin(a) * 0.36, 0.78, math.cos(a) * 0.36)]
        parts.append(sweep(path, lambda u: 0.022, 4))
    top = tube_ring(0.1, 0.02, 0.0, 4, 10)
    turned(top, rot_x(math.pi / 2), (0, 0.92, 0))
    return join(*parts, top), 500, 30


def pick_splinter():
    # A shard piece: a thin splinter of crystal, unit like the octahedron it replaces.
    o = lathe([(0.5, 0.0), (0.1, 0.18), (-0.2, 0.16), (-0.5, 0.0)], 5)
    deform(o, lambda p: Vector((p.x + 0.08 * p.y, p.y, p.z * 0.7)))
    return o, 60, 15


def pick_letter():
    # The dream's note: a folded letter, its flap lifted, 0.9 x 1.2 m lying flat.
    sheet = box((0, 0, 0), (0.45, 0.015, 0.6), 0.004)
    remesh(sheet, 0.05)
    deform(sheet, lambda p: Vector((p.x, p.y + 0.04 * math.sin(p.z * 3) + 0.06 * max(0.0, p.x - 0.2), p.z)))
    flap = slab([(-0.45, 0.0), (0.45, 0.0), (0.0, 0.45)], 0.02)
    turned(flap, rot_x(-math.pi / 2 + 0.35), (0, 0.03, 0.55))
    fold = box((0, 0.02, -0.05), (0.44, 0.004, 0.006))
    return join(sheet, flap, fold), 260, 25


def pick_letter_seal():
    # The wax seal on the flap: a blob with a pressed rim and a sprig.
    o = lathe([(0.03, 0.0), (0.03, 0.08), (0.01, 0.11), (-0.02, 0.1), (-0.02, 0.0)], 12)
    turned(o, rot_x(0.35), (0, 0.15, 0.22))
    return o, 60, 30


def pick_chest():
    # A little travelling chest, 1.0 x 0.7 x 0.8 m, origin at the bottom centre: planked
    # sides, iron corners and bands, a lock plate. The lid is PickChestLid.
    body = box((0, 0.3, 0), (0.48, 0.3, 0.38), 0.02)
    det = []
    for sx in (-1, 1):
        for sz in (-1, 1):
            det.append(box((sx * 0.47, 0.3, sz * 0.37), (0.035, 0.31, 0.035), 0.01))
    for x in (-0.28, 0.28):
        det.append(box((x, 0.3, 0), (0.03, 0.31, 0.395), 0.005))
    for y in (0.15, 0.45):
        for sz in (-1, 1):
            det.append(box((0, y, sz * 0.385), (0.46, 0.004, 0.006)))
    det.append(box((0, 0.48, 0.39), (0.07, 0.09, 0.015), 0.01))
    return join(body, *det), 360, 30


def pick_chest_lid():
    # The domed lid, hinged at its back bottom edge (origin), closed it sits on the chest.
    rows = []
    for i in range(9):
        a = i / 8 * math.pi
        rows.append((math.cos(a) * 0.4, math.sin(a) * 0.18))
    pts = [(z, y) for z, y in rows]
    o = slab([(z, y) for z, y in pts], 1.0, 0.01)
    turned(o, rot_y(math.pi / 2), (0, 0, 0))
    bands = []
    for x in (-0.28, 0.28):
        b = sweep([(x, math.sin(i / 8 * math.pi) * 0.19, math.cos(i / 8 * math.pi) * 0.41) for i in range(9)], lambda u: 0.02, 4, tip=False, base=False)
        bands.append(b)
    hasp = box((0, 0.03, 0.41), (0.05, 0.06, 0.012), 0.006)
    o = join(o, *bands, hasp)
    turned(o, None, (0, 0, 0.4))  # hinge at the back edge
    return o, 260, 30


def pick_packet():
    # A sealed card packet, 0.62 x 0.9 x 0.07 m: a pillowed foil wrapper, a tear strip.
    o = box((0, 0, 0), (0.31, 0.41, 0.03), 0.02, segs=2)
    remesh(o, 0.025)
    deform(o, lambda p: Vector((p.x, p.y, p.z * (1.0 + 0.6 * (1 - (p.y / 0.42) ** 2) * (1 - (p.x / 0.32) ** 2)))))
    lumps(o, 0.004, 14.0, 2.0)
    strip = box((0, 0.3, 0.05), (0.31, 0.012, 0.004))
    return join(o, strip), 300, 35


def pick_packet_crimp():
    # The crimped ends: zigzag seams top and bottom.
    parts = []
    for y in (-0.47, 0.47):
        pts = []
        for i in range(13):
            pts.append((-0.33 + i * 0.055, y + (0.03 if i % 2 else -0.03) * (1 if y > 0 else -1) * 0.6))
        pts += [(0.33, y + (0.04 if y > 0 else -0.04)), (-0.33, y + (0.04 if y > 0 else -0.04))]
        parts.append(slab(pts, 0.035))
    return join(*parts), 160, 20


def pick_beacon():
    # One of the hub's four lamp towers, 6.4 m: a tapered tower of stacked stone with
    # windows, a gallery rail and a lantern cage (the lamp glows in the game).
    tower = lathe([(5.6, 0.3), (5.5, 0.38), (5.4, 0.38), (5.35, 0.32), (0.3, 0.48), (0.2, 0.6), (0.0, 0.6)], 8)
    lumps(tower, 0.02, 2.5, 1.0)
    rail = tube_ring(0.5, 0.025, 5.9, 4, 12)
    posts = [rod((math.sin(a) * 0.5, 5.5, math.cos(a) * 0.5), (math.sin(a) * 0.5, 5.9, math.cos(a) * 0.5), 0.02, 4) for a in [i / 6 * TAU for i in range(6)]]
    cage = [rod((math.sin(a) * 0.25, 5.6, math.cos(a) * 0.25), (math.sin(a) * 0.22, 6.5, math.cos(a) * 0.22), 0.025, 4) for a in [i / 4 * TAU + 0.4 for i in range(4)]]
    cap = lathe([(7.0, 0.0), (6.9, 0.05), (6.5, 0.36), (6.45, 0.0)], 8)
    wins = [box((math.sin(a) * 0.45, 2.4 + k * 1.6, math.cos(a) * 0.45), (0.08, 0.18, 0.04), 0.01, rot_y(a)) for k in range(2) for a in (0.4, 2.5, 4.4)]
    return join(tower, rail, *posts, *cage, cap, *wins), 600, 30


# ---------------------------------------------------------------------------------
# Exit doorways, one per door kind (route.rs), standing on the portal. Origin at the
# foot, facing +Z, about 2.4 m wide and 3.4 m tall; the opening is left empty.
# ---------------------------------------------------------------------------------


def _arch(w, h, thick, spring, sides=4, depth=0.35):
    """A round-topped surround: two jambs and a half-ring head."""
    path = [(-w, 0.0, 0)] + [(-w, spring, 0)] + [(-math.cos(a) * w, spring + math.sin(a) * (h - spring), 0) for a in [i / 12 * math.pi for i in range(1, 12)]] + [(w, spring, 0), (w, 0.0, 0)]
    o = sweep(path, lambda u: thick, sides, tip=True, base=True)
    deform(o, lambda p: Vector((p.x, p.y, p.z * depth / thick)))
    return o


def exit_plain():
    # A plain stone arch with a keystone and a step.
    o = _arch(1.1, 3.3, 0.22, 2.2)
    key = box((0, 3.35, 0), (0.16, 0.2, 0.2), 0.02)
    step = box((0, 0.06, 0.2), (1.4, 0.06, 0.45), 0.02)
    return join(o, key, step), 320, 30


def exit_calm():
    # A soft arch hung with drawn-back curtains, a cushion step.
    o = _arch(1.1, 3.2, 0.14, 2.3, 6)
    curt = []
    for sd in (-1, 1):
        c = lathe([(3.1, 0.06), (2.0, 0.12), (1.0, 0.2), (0.4, 0.16), (0.0, 0.22)], 8, cap_top=False, cap_bottom=False)
        deform(c, lambda p, sd=sd: Vector((p.x * 0.6 + sd * (0.92 - 0.1 * (1 - abs(p.y - 1.0) / 2)), p.y, p.z * 0.4 + 0.12)))
        curt.append(c)
    tie = [tube_ring(0.18, 0.03, 1.0, 4, 10)]
    for t_ in tie:
        turned(t_, None, (-0.92, 0, 0.12))
    step = Meta(res=0.08).ell((0, 0.12, 0.4), (1.1, 0.14, 0.4)).mesh()
    return join(o, *curt, *tie, step), 450, 40


def exit_hunt():
    # A toothed gate: jagged jambs and a lintel of fangs hanging into the opening.
    jambs = [slab([(sd * 1.0, 0.0), (sd * 1.35, 0.0), (sd * 1.3, 1.2), (sd * 1.42, 1.5), (sd * 1.28, 2.2), (sd * 1.4, 2.6), (sd * 1.3, 3.2), (sd * 1.0, 3.2), (sd * 1.05, 2.0)], 0.4) for sd in (-1, 1)]
    lintel = slab([(-1.45, 3.1), (1.45, 3.1), (1.35, 3.55), (-1.35, 3.55)], 0.45)
    fangs = []
    for i in range(7):
        x = -0.85 + i * 0.28
        L = 0.35 + 0.25 * ((i * 3) % 4) / 3
        fangs.append(cone((x, 3.12, 0), (x + 0.03, 3.12 - L, 0.05), 0.08, 5))
    return join(*jambs, lintel, *fangs), 360, 25


def exit_hoard():
    # A treasure-chest door: a squat banded frame with a domed lid for a head, studs, a
    # big lock plate on the head.
    o = _arch(1.1, 3.0, 0.2, 2.4)
    bands = [box((sd * 1.1, 1.2, 0.0), (0.05, 1.2, 0.24)) for sd in (-1, 1)]
    studs = [Meta(res=0.03).ball((sd * 1.1, y, 0.22), 0.05).mesh() for sd in (-1, 1) for y in (0.4, 1.0, 1.6, 2.2)]
    lock = box((0, 3.05, 0.22), (0.2, 0.22, 0.05), 0.03)
    return join(o, *bands, *studs, lock), 420, 30


def exit_rest():
    # A bedroom door left ajar in its frame, a dressing gown on the hook, slippers.
    fr = join(box((-1.0, 1.55, 0), (0.08, 1.55, 0.14), 0.02), box((1.0, 1.55, 0), (0.08, 1.55, 0.14), 0.02), box((0, 3.15, 0), (1.08, 0.08, 0.14), 0.02))
    leaf = box((0.0, 0.0, 0.0), (0.45, 1.5, 0.035), 0.01)
    turned(leaf, None, (0.45, 1.52, 0))
    turned(leaf, rot_y(1.2), (-0.93, 0, 0))
    knob = Meta(res=0.02).ball((-0.93 + math.cos(1.2) * 0.82, 1.5, -math.sin(1.2) * 0.82 + 0.06), 0.05).mesh()
    gown = Meta(res=0.06).cap((1.15, 2.5, 0.18), (1.2, 1.2, 0.2), 0.16).mesh()
    slippers = [Meta(res=0.03).ell((x, 0.05, 0.5), (0.07, 0.05, 0.14)).mesh() for x in (-0.25, -0.05)]
    return join(fr, leaf, knob, gown, *slippers), 360, 30


def exit_moth():
    # A door framed by a great moth's wings: two pairs of scalloped wings either side of a
    # narrow arch, feathered antennae over the top.
    o = _arch(0.8, 3.1, 0.12, 2.4)
    wings = []
    for sd in (-1, 1):
        for (y0, sc) in ((2.0, 1.0), (0.9, 0.7)):
            pts = []
            for i in range(14):
                a = i / 13 * math.pi
                r = sc * (1.0 + 0.1 * math.sin(a * 6))
                pts.append((sd * (0.85 + math.sin(a) * r * 1.1), y0 + math.cos(a) * r * 0.8))
            w = slab(pts, 0.05)
            wings.append(w)
    ant = [sweep([(sd * 0.1, 3.1, 0), (sd * 0.35, 3.6, 0.05), (sd * 0.6, 3.9, 0.0)], lambda u: 0.03 * (1 - u) + 0.01, 4) for sd in (-1, 1)]
    return join(o, *wings, *ant), 420, 25


def exit_red():
    # A red lacquer gate: two posts, a double lintel with upturned ends, a tablet between.
    posts = [lathe([(3.0, 0.14), (0.15, 0.16), (0.0, 0.22)], 8) for _ in (-1, 1)]
    for p, sd in zip(posts, (-1, 1)):
        turned(p, None, (sd * 1.1, 0, 0))
    top = sweep([(-1.75, 3.5, 0), (-1.1, 3.35, 0), (0.0, 3.3, 0), (1.1, 3.35, 0), (1.75, 3.5, 0)], lambda u: 0.12, 4)
    deform(top, lambda p: Vector((p.x, p.y, p.z * 1.6)))
    tie = box((0, 2.85, 0), (1.3, 0.07, 0.09), 0.01)
    tab = box((0, 3.08, 0.02), (0.18, 0.22, 0.04), 0.01)
    return join(*posts, top, tie, tab), 300, 30


def exit_rift():
    # A torn gap in the world: ragged paper-like edges round an irregular opening, flakes
    # peeling away.
    pts_o, pts_i = [], []
    for i in range(24):
        a = i / 24 * TAU
        n = noise.noise(Vector((math.cos(a) * 2, math.sin(a) * 2, 0.5)))
        r_in = 1.0 + 0.25 * n + 0.1 * (i % 2)
        pts_i.append((math.sin(a) * r_in * 0.95, 1.7 + math.cos(a) * r_in * 1.5))
        pts_o.append((math.sin(a) * (r_in + 0.35) * 0.95, 1.7 + math.cos(a) * (r_in + 0.35) * 1.5))
    bm = bmesh.new()
    vo = [bm.verts.new((x, y, 0.04)) for x, y in pts_o]
    vi = [bm.verts.new((x, y, 0.04)) for x, y in pts_i]
    bo = [bm.verts.new((x, y, -0.04)) for x, y in pts_o]
    bi = [bm.verts.new((x, y, -0.04)) for x, y in pts_i]
    n = len(vo)
    for j in range(n):
        k = (j + 1) % n
        bm.faces.new((vo[j], vo[k], vi[k], vi[j]))
        bm.faces.new((bo[k], bo[j], bi[j], bi[k]))
        bm.faces.new((vi[j], vi[k], bi[k], bi[j]))
        bm.faces.new((vo[k], vo[j], bo[j], bo[k]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    ring = from_bmesh(bm)
    deform(ring, lambda p: Vector((p.x, p.y, p.z + 0.12 * noise.noise(p * 2.0))))
    flakes = []
    for k in range(5):
        a = k * 1.3
        f = slab([(0, 0), (0.15, 0.05), (0.1, 0.18)], 0.02)
        turned(f, rot_z(a), (math.sin(a) * 1.6, 1.7 + math.cos(a) * 2.1, 0.2))
        flakes.append(f)
    return join(ring, *flakes), 300, 20


# ---------------------------------------------------------------------------------
# The basement's leftovers.
# ---------------------------------------------------------------------------------


def base_rug():
    # A round rug, unit like a cylinder (radius 0.5): a woven border ring, a medallion, a
    # fringe of tassels; the top stays flat to walk on.
    top = lathe([(0.5, 0.0), (0.5, 0.42), (0.47, 0.46), (0.3, 0.48), (-0.5, 0.48), (-0.5, 0.0)], 40)
    def border(p):
        r = Vector((p.x, 0, p.z)).length
        d = 0.04 * (smoothstep(0.36, 0.38, r) - smoothstep(0.41, 0.43, r)) + 0.03 * (smoothstep(0.1, 0.12, r) - smoothstep(0.15, 0.17, r))
        return Vector((p.x, p.y + d if p.y > 0.45 else p.y, p.z))
    remesh(top, 0.02)
    deform(top, border)
    fringe = []
    for k in range(36):
        a = k / 36 * TAU
        fringe.append(box((math.sin(a) * 0.52, -0.3, math.cos(a) * 0.52), (0.008, 0.08, 0.03), 0.0, rot_y(a)))
    return join(top, *fringe), 500, 30


def base_cellar_door():
    # An old cellar door surround, unit like the wire frame it replaces (x, y -0.5..0.5,
    # z thin): heavy jambs, a cambered beam, iron strap hinges and a worn sill.
    jambs = [box((sd * 0.45, 0.0, 0), (0.05, 0.5, 0.5), 0.01) for sd in (-1, 1)]
    beam = box((0, 0.46, 0), (0.52, 0.06, 0.55), 0.01)
    deform(beam, lambda p: Vector((p.x, p.y + 0.03 * (1 - (p.x / 0.5) ** 2), p.z)))
    sill = box((0, -0.48, 0), (0.48, 0.02, 0.6), 0.005)
    hinges = [box((-0.4, y, 0.52), (0.1, 0.012, 0.01)) for y in (-0.25, 0.25)]
    return join(*jambs, beam, sill, *hinges), 200, 30


def base_step():
    # A worn wooden step, unit box: a dished tread, a rounded nosing, plank seams.
    o = box((0, 0, 0), (0.5, 0.5, 0.5), 0.04, segs=2)
    remesh(o, 0.05)
    deform(o, lambda p: Vector((p.x, p.y - (0.04 * (1 - (p.z / 0.5) ** 2) * (1 - (p.x / 0.5) ** 2) if p.y > 0.45 else 0.0), p.z)))
    return o, 160, 30


def base_journal():
    # The ledger: a thick open journal, unit box (scaled flat by the game): two page blocks
    # bowed up from the spine, a ribbon, a pen in the gutter.
    pages = []
    for sd in (-1, 1):
        p = box((sd * 0.24, 0.0, 0), (0.23, 0.3, 0.46), 0.02)
        deform(p, lambda q, sd=sd: Vector((q.x, q.y + 0.25 * math.sin(min(1.0, abs(q.x) / 0.47) * math.pi * 0.5) - 0.05, q.z)))
        pages.append(p)
    cover = box((0, -0.35, 0), (0.52, 0.12, 0.5), 0.02)
    pen = rod((-0.02, 0.3, -0.4), (0.03, 0.3, 0.4), 0.025, 5)
    return join(*pages, cover, pen), 260, 30


def base_frame():
    # A picture frame for a found card, unit box: a moulded border, the card inset.
    border = []
    for (x, y, hx, hy) in ((0, 0.46, 0.5, 0.04), (0, -0.46, 0.5, 0.04), (0.46, 0, 0.04, 0.5), (-0.46, 0, 0.04, 0.5)):
        border.append(box((x, y, 0), (hx, hy, 0.5), 0.02))
    card = box((0, 0, -0.2), (0.42, 0.42, 0.2))
    return join(*border, card), 120, 30


def obj_plane():
    # A paper plane, nose along +Y (the game lays it over), unit-ish.
    body = slab([(0.0, 0.5), (0.3, -0.5), (0.0, -0.35), (-0.3, -0.5)], 0.02)
    keel = slab([(0.0, 0.5), (0.0, -0.5), (-0.12, -0.45)], 0.02)
    turned(keel, rot_y(math.pi / 2))
    deform(body, lambda p: Vector((p.x, p.y, p.z + 0.2 * abs(p.x))))
    return join(body, keel), 60, 20


def obj_key():
    # An old key, unit: a looped bow, a long shank, a toothed bit.
    bow = tube_ring(0.18, 0.04, 0.0, 6, 16)
    turned(bow, rot_x(math.pi / 2), (0, 0.3, 0))
    shank = rod((0, 0.12, 0), (0, -0.5, 0), 0.04, 6)
    bit = slab([(0.0, -0.32), (0.16, -0.32), (0.16, -0.38), (0.1, -0.38), (0.1, -0.42), (0.16, -0.42), (0.16, -0.48), (0.0, -0.48)], 0.04)
    return join(bow, shank, bit), 200, 30


def obj_seed():
    # A winged seed (a sycamore key): a fat seed and one veined wing.
    seed = Meta(res=0.05).ell((0, -0.35, 0), (0.15, 0.12, 0.1)).mesh()
    wing = slab([(0.0, -0.3), (0.18, 0.1), (0.12, 0.45), (-0.02, 0.5), (-0.12, 0.2), (-0.08, -0.25)], 0.02)
    return join(seed, wing), 120, 30


def obj_bark():
    # A curl of bark, unit cylinder space: a rough half-pipe, ridged outside.
    o = lathe([(0.5, 0.42), (-0.5, 0.4)], 16, lambda th, y, r, u: (r * (1 + 0.06 * math.sin(th * 9)), y, 0.0), cap_top=False, cap_bottom=False)
    deform(o, lambda p: Vector((p.x, p.y, abs(p.z) * 0.6 + 0.0 if p.x > 0 else p.z)))
    return o, 160, 30


def obj_leaf():
    # A leaf, unit sphere space flattened: a pointed blade, midrib and veins raised.
    o = slab([(0.0, -0.5), (0.25, -0.2), (0.35, 0.15), (0.0, 0.5), (-0.35, 0.15), (-0.25, -0.2)], 0.05, 0.02)
    turned(o, rot_x(math.pi / 2))
    deform(o, lambda p: Vector((p.x, p.y + 0.1 * p.x * p.x * 4, p.z)))
    rib = rod((0, 0.04, -0.5), (0, 0.04, 0.5), 0.03, 4)
    return join(o, rib), 100, 30


def obj_photo():
    # A photograph, unit box: a white border, the picture slightly recessed, a curled corner.
    o = box((0, 0, 0), (0.5, 0.5, 0.5), 0.02)
    deform(o, lambda p: Vector((p.x, p.y + (0.3 * (p.x - 0.3) * (p.z - 0.3) if p.x > 0.3 and p.z > 0.3 else 0.0), p.z)))
    pic = box((0, 0.52, -0.05), (0.42, 0.02, 0.38))
    return join(o, pic), 80, 30


def obj_page():
    # A folded page, unit box: creased in three, the top fold lifted.
    parts = []
    for k, (z, tilt) in enumerate(((-0.33, 0.12), (0.0, 0.0), (0.33, -0.25))):
        p = box((0, 0, z), (0.5, 0.5, 0.165), 0.0)
        turned(p, rot_x(tilt), (0, 0, 0))
        parts.append(p)
    return join(*parts), 60, 20


BATCH4 = {
    "PickShard": pick_shard,
    "PickCage": pick_cage,
    "PickSplinter": pick_splinter,
    "PickLetter": pick_letter,
    "PickLetterSeal": pick_letter_seal,
    "PickChest": pick_chest,
    "PickChestLid": pick_chest_lid,
    "PickPacket": pick_packet,
    "PickPacketCrimp": pick_packet_crimp,
    "PickBeacon": pick_beacon,
    "ExitPlain": exit_plain,
    "ExitCalm": exit_calm,
    "ExitHunt": exit_hunt,
    "ExitHoard": exit_hoard,
    "ExitRest": exit_rest,
    "ExitMoth": exit_moth,
    "ExitRed": exit_red,
    "ExitRift": exit_rift,
    "BaseRug": base_rug,
    "BaseCellarDoor": base_cellar_door,
    "BaseStep": base_step,
    "BaseJournal": base_journal,
    "BaseFrame": base_frame,
    "ObjPlane": obj_plane,
    "ObjKey": obj_key,
    "ObjSeed": obj_seed,
    "ObjBark": obj_bark,
    "ObjLeaf": obj_leaf,
    "ObjPhoto": obj_photo,
    "ObjPage": obj_page,
}


MORE = {
    # Foes.
    "PacerTop": pacer_top,
    "StalkerBody": stalker_body,
    "StalkerHead": stalker_head,
    "MimicBody": mimic_body,
    "SentryTower": sentry_tower,
    "DrifterBell": drifter_bell,
    "DrifterFrill": drifter_frill,
    "JesterBody": jester_body,
    "JesterHat": jester_hat,
    "ToothBody": tooth_body,
    "ToothFang": tooth_fang,
    "WeeperBody": weeper_body,
    "WeeperHead": weeper_head,
    "LullabyBox": lullaby_box,
    "LullabyKey": lullaby_key,
    "MothBody": moth_body,
    "MothWing": moth_wing,
    "MaskFace": mask_face,
    "MaskCloak": mask_cloak,
    "LeechBody": leech_body,
    # Props.
    "ColumnDrum": column_drum,
    "ColumnCap": column_cap,
    "StairSlab": stair_slab,
    "BloomPetal": bloom_petal,
    "BloomHeart": bloom_heart,
    "TotemHead": totem_head,
    "TotemWing": totem_wing,
    "DoorFrame": door_frame,
    "DoorLeaf": door_leaf,
    "Chair": chair,
    "Lamp": lamp,
    "LampShade": lamp_shade,
    "ClockFace": clock_face,
    # The leviathan's extras.
    "LevFin": lev_fin,
    "LevLure": lev_lure,
    # Effects.
    "FxUmbrella": fx_umbrella,
    "FxLantern": fx_lantern,
    "FxBicycle": fx_bicycle,
    "FxCat": fx_cat,
    "FxMushroom": fx_mushroom,
    "FxFrog": fx_frog,
    # The Gray Man.
    "GrayCoat": gray_coat,
    "GrayHead": gray_head,
    "GrayHat": gray_hat,
    # Sightings.
    "WhaleBody": whale_body,
    "WhaleTail": whale_tail,
    "TrainCar": train_car,
    "TinyHouse": tiny_house,
    "BusStop": bus_stop,
    "PaperBird": paper_bird,
    # The basement.
    "MusicBox": music_box,
    "MusicLid": music_lid,
    "Dancer": dancer,
    "Plinth": plinth,
    "Armchair": armchair,
}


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
    **MORE,
    **_place_parts(),
    **FLOOR,
    **BATCH2,
    **BATCH3,
    **BATCH4,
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
