# Run by `tametsume film` inside Blender: blender -b --python film.py -- job.json
# Renders each clip (an animation of the glb) as PNG frames from each view, the blade drawn from
# the clip's own record of where it points.
import bpy, sys, math, os, json
from mathutils import Vector

job = json.load(open(sys.argv[sys.argv.index('--') + 1]))
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.fps = 60
bpy.ops.import_scene.gltf(filepath=job['glb'])
armature = next(o for o in scene.objects if o.type == 'ARMATURE')
engines = [e.identifier for e in bpy.types.RenderSettings.bl_rna.properties['engine'].enum_items]
scene.render.engine = 'BLENDER_EEVEE_NEXT' if 'BLENDER_EEVEE_NEXT' in engines else 'BLENDER_EEVEE'
scene.view_settings.view_transform = 'Standard'
for m in bpy.data.materials:
    # Cut-out hair and lashes are drawn as cut-outs, from both sides.
    if hasattr(m, 'surface_render_method'):
        m.surface_render_method = 'DITHERED'
    m.use_backface_culling = False
scene.render.resolution_x, scene.render.resolution_y = job['width'], job['height']
world = bpy.data.worlds.new('film')
scene.world = world
world.use_nodes = True
world.node_tree.nodes['Background'].inputs[0].default_value = (0.75, 0.77, 0.82, 1)
camera_data = bpy.data.cameras.new('film')
camera_data.type = 'ORTHO'
camera = bpy.data.objects.new('film', camera_data)
scene.collection.objects.link(camera)
scene.camera = camera
bones = armature.pose.bones
hips = bones.get('J_Bip_C_Hips') or bones[0]
hand = bones.get('J_Bip_R_Hand')

bpy.ops.mesh.primitive_cylinder_add(radius=0.012, depth=1.0, vertices=8)
blade = bpy.context.active_object
material = bpy.data.materials.new('blade')
material.use_nodes = True
material.node_tree.nodes['Principled BSDF'].inputs['Base Color'].default_value = (0.8, 0.83, 0.9, 1)
blade.data.materials.append(material)
blade.rotation_mode = 'QUATERNION'


def blender(v):
    # The clip's [right, up, forward-is-minus-z] space is glTF's; Blender is z up.
    return Vector((v[0], -v[2], v[1]))


def place_blade(clip, frame):
    rows = clip.get('check') or []
    if not hand or clip.get('length', 0) <= 0 or not (rows or clip.get('point')):
        blade.hide_render = True
        return
    if clip.get('point'):
        # Where the file says how the sword sits in the hand, the hand carries it (a game's
        # exporter may write `check` once and leave it): the hand's turn from rest, applied to it.
        rest = (armature.matrix_world @ hand.bone.matrix_local).to_3x3()
        now = (armature.matrix_world @ hand.matrix).to_3x3()
        way = ((now @ rest.inverted()) @ blender(clip['point'])).normalized()
    else:
        way = blender(rows[min(frame, len(rows) - 1)][3:6]).normalized()
    grip = armature.matrix_world @ (hand.head + (hand.tail - hand.head) * 0.6)
    a, b = grip - way * clip['handle'], grip + way * clip['length']
    blade.location = (a + b) / 2
    blade.scale = (1, 1, (b - a).length)
    blade.rotation_quaternion = way.to_track_quat('Z', 'Y')
    blade.hide_render = False


for clip in job['clips']:
    action = bpy.data.actions.get(clip['action'])
    if action is None:
        print('film: no action', clip['action'])
        continue
    armature.animation_data_create()
    armature.animation_data.action = action
    if hasattr(armature.animation_data, 'action_slot') and getattr(action, 'slots', None):
        armature.animation_data.action_slot = action.slots[0]
    first = int(action.frame_range[0])
    for frame in clip['frames']:
        scene.frame_set(first + frame)
        place_blade(clip, frame)
        at = armature.matrix_world @ hips.head
        for view in job['views']:
            yaw, pitch = math.radians(view['yaw']), math.radians(view['pitch'])
            # Seen from in front at yaw 0 (the character faces glTF -z, Blender +y).
            out = Vector((math.sin(yaw) * math.cos(pitch), math.cos(yaw) * math.cos(pitch), math.sin(pitch)))
            camera.location = Vector((at.x, at.y, 0.85)) + out * 6
            camera.rotation_euler = out.to_track_quat('Z', 'Y').to_euler()
            camera_data.ortho_scale = view['span']
            scene.render.filepath = os.path.join(job['out'], f"{clip['action']}.{view['name']}.{frame:04d}.png")
            bpy.ops.render.render(write_still=True)
print('film: done')
