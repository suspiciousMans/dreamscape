"""Stand-in 'photo' of a clay miniature set, rendered physically (Cycles), to compare the game against."""
import sys, math, bpy
sys.path.insert(0, __import__("os").path.dirname(__file__))
from render_hands import material, light
from mathutils import Vector
import bmesh

bpy.ops.wm.read_factory_settings(use_empty=True)
sc = bpy.context.scene
sc.render.engine = "CYCLES"; sc.cycles.device = "CPU"; sc.cycles.samples = 48
sc.render.resolution_x, sc.render.resolution_y = 640, 360
sc.view_settings.view_transform = "Standard"

def add(op, mat, loc, scale=(1,1,1), rot=(0,0,0), sub=2, lump=0.04, **kw):
    op(location=loc, **kw)
    o = bpy.context.object
    o.scale = scale; o.rotation_euler = rot
    m = o.modifiers.new("s", "SUBSURF"); m.levels = sub; m.render_levels = sub
    d = o.modifiers.new("d", "DISPLACE"); t = bpy.data.textures.new("n", "CLOUDS"); t.noise_scale = 0.6; d.texture = t; d.strength = lump
    o.data.materials.append(mat)
    bpy.ops.object.shade_smooth()
    return o

green = material("g", (0.32, 0.55, 0.3), dents=1.6, scale=0.05)
ground = add(bpy.ops.mesh.primitive_cube_add, green, (0, 0, -0.5), (8, 8, 0.5), sub=3, lump=0.08)
stem = material("st", (0.9, 0.85, 0.7), scale=0.2); cap = material("cp", (0.85, 0.2, 0.18), scale=0.2)
add(bpy.ops.mesh.primitive_cylinder_add, stem, (-1.4, 1.2, 0.5), (0.18, 0.18, 0.5))
add(bpy.ops.mesh.primitive_uv_sphere_add, cap, (-1.4, 1.2, 1.05), (0.7, 0.7, 0.35))
white = material("w", (0.92, 0.9, 0.86), scale=0.2)
add(bpy.ops.mesh.primitive_uv_sphere_add, white, (0.2, 1.6, 0.8), (0.28, 0.22, 0.75))
add(bpy.ops.mesh.primitive_uv_sphere_add, white, (0.2, 1.6, 1.75), (0.24, 0.24, 0.32))
red = material("r", (0.85, 0.12, 0.12), scale=0.2)
add(bpy.ops.mesh.primitive_uv_sphere_add, red, (-0.6, -0.2, 0.45), (0.6, 0.55, 0.45))
add(bpy.ops.mesh.primitive_torus_add, red, (-0.6, -0.2, 0.45), (0.9, 0.9, 1.6), major_radius=1.0, minor_radius=0.08)
pink = material("p", (0.95, 0.6, 0.85), scale=0.2)
add(bpy.ops.mesh.primitive_uv_sphere_add, pink, (1.6, 0.2, 1.2), (0.8, 0.8, 0.45))
for i in range(4):
    add(bpy.ops.mesh.primitive_cylinder_add, pink, (1.3 + i * 0.2, 0.2, 0.5), (0.06, 0.06, 0.45))
wallm = material("h", (0.55, 0.65, 0.5), scale=0.2); roof = material("rf", (0.6, 0.3, 0.25), scale=0.2)
for i in range(6):
    x = -4 + i * 1.6
    add(bpy.ops.mesh.primitive_cube_add, wallm, (x, 5, 0.6), (0.6, 0.6, 0.6))
    add(bpy.ops.mesh.primitive_cone_add, roof, (x, 5, 1.55), (0.85, 0.85, 0.4))
sky = material("sky", (0.55, 0.72, 0.9), dents=0.2)
bpy.ops.mesh.primitive_plane_add(location=(0, 9, 3), rotation=(math.pi / 2, 0, 0), size=30)
bpy.context.object.data.materials.append(sky)
w = bpy.data.worlds.new("w"); sc.world = w; w.use_nodes = True
w.node_tree.nodes["Background"].inputs[0].default_value = (0.8, 0.75, 0.7, 1); w.node_tree.nodes["Background"].inputs[1].default_value = 0.35
light("AREA", (3, -3, 5), 900, (1.0, 0.88, 0.72), size=3)
light("AREA", (-5, -2, 2), 200, (0.8, 0.85, 1.0), size=4)
light("AREA", (0, 7, 4), 400, (1.0, 0.95, 0.9), size=2)
cd = bpy.data.cameras.new("c"); cd.lens = 18; cd.dof.use_dof = True; cd.dof.focus_distance = 5.2; cd.dof.aperture_fstop = 1.4
cam = bpy.data.objects.new("c", cd); sc.collection.objects.link(cam); sc.camera = cam
cam.location = (0, -4.2, 1.3)
cam.rotation_euler = (Vector((0, 1.5, 0.8)) - cam.location).to_track_quat("-Z", "Y").to_euler()
sc.render.filepath = sys.argv[-1]
bpy.ops.render.render(write_still=True)
