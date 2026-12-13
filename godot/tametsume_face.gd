## Takes the pictures `tametsume face` judges a face from: per expression and per angle round the
## head (a camera fixed to the head bone, so the head's own turn does not move it), the frame as
## the game draws it and an ID picture with each part of the face in a flat colour, with the hair
## shown and hidden.
##
##   var probe := preload("res://addons/tametsume/tametsume_face.gd").new()
##   add_child(probe)
##   probe.setup(skeleton, "J_Bip_C_Head", "user://face")
##   probe.part("skin", "Face_00_SKIN", Color8(255, 200, 180))     # by material name
##   probe.part("sclera", "EYE_WHITE", Color8(255, 255, 255))
##   probe.part("iris", "EYE_IRIS", Color8(0, 120, 255))
##   probe.part("brow", "FACE_BROW", Color8(80, 40, 20))
##   probe.part("mouth", "FACE_MOUTH", Color8(200, 0, 0))
##   probe.part("teeth", "TEETH", Color8(0, 255, 255))
##   probe.part("hair", "HAIR", Color8(120, 60, 200))
##   probe.hair([hair_mesh])
##   await probe.shoot("blink", {"blink": 1.0}, face_mesh, [0, 28, -42, 72, 90, -90], 1.0)
##   probe.save()
##
## Material names are matched as substrings of each surface's material `resource_name`, across
## every MeshInstance3D under the skeleton. Pause the game while shooting.
extends Node

var _skel: Skeleton3D
var _head := -1
var _dir := "user://face"
var _parts := {}
var _hair: Array = []
var _shots: Array = []
var distance := 0.6
var size := 0.32
var pixels := 540
const ID_LAYER := 20


func setup(skeleton: Skeleton3D, head_bone: String, dir := "user://face") -> void:
	_skel = skeleton
	_head = skeleton.find_bone(head_bone)
	_dir = dir
	DirAccess.make_dir_recursive_absolute(ProjectSettings.globalize_path(dir))
	process_mode = Node.PROCESS_MODE_ALWAYS


func part(name: String, material_name: String, colour: Color) -> void:
	_parts[name] = {"match": material_name, "colour": colour}


## Meshes hidden in the `no_hair` cut.
func hair(meshes: Array) -> void:
	_hair = meshes


func _meshes() -> Array:
	return _skel.find_children("*", "MeshInstance3D", true, false)


func _camera(angle: float) -> Camera3D:
	var view := SubViewport.new()
	view.size = Vector2i(pixels, pixels)
	view.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	view.world_3d = _skel.get_world_3d()
	add_child(view)
	var cam := Camera3D.new()
	cam.projection = Camera3D.PROJECTION_ORTHOGONAL
	cam.size = size
	view.add_child(cam)
	var head := _skel.global_transform * _skel.get_bone_global_pose(_head)
	var centre := head.origin + head.basis.y.normalized() * 0.08
	# The head's front is +Z on a VRM; round it by `angle`, positive to her left.
	var front := head.basis.z.normalized().rotated(head.basis.y.normalized(), deg_to_rad(angle))
	cam.global_transform = Transform3D(Basis(), centre + front * distance).looking_at(centre, head.basis.y.normalized())
	return cam


func _grab(cam: Camera3D, file: String) -> void:
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	cam.get_viewport().get_texture().get_image().save_png(_dir.path_join(file))


func _id(cam: Camera3D, file: String, hide_hair: bool) -> void:
	var saved := []
	for mesh in _meshes():
		var m: MeshInstance3D = mesh
		if m.mesh == null:
			continue
		for s in m.mesh.get_surface_count():
			var mat := m.get_active_material(s)
			var name := mat.resource_name if mat != null else ""
			for p in _parts:
				if name.containsn(_parts[p]["match"]) and not (hide_hair and m in _hair):
					var flat := StandardMaterial3D.new()
					flat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
					flat.albedo_color = _parts[p]["colour"]
					flat.transparency = mat.transparency if mat is BaseMaterial3D else BaseMaterial3D.TRANSPARENCY_DISABLED
					saved.append([m, s, m.get_surface_override_material(s), m.layers])
					m.set_surface_override_material(s, flat)
					m.layers = 1 << (ID_LAYER - 1)
					break
	var black := Environment.new()
	black.background_mode = Environment.BG_COLOR
	black.background_color = Color.BLACK
	cam.environment = black
	cam.cull_mask = 1 << (ID_LAYER - 1)
	await _grab(cam, file)
	for row in saved:
		row[0].set_surface_override_material(row[1], row[2])
		row[0].layers = row[3]


## One expression at each angle, with the hair and without. `weights` are blend shape names on
## `face` and their values; `closed` how shut the expression means the eyes (0 to 1); `covered`
## the eyes left out on purpose (a wink, a fringe over one eye).
func shoot(expression: String, weights: Dictionary, face: MeshInstance3D, angles: Array, closed := 0.0, covered := []) -> void:
	var before := {}
	for shape in weights:
		var k := face.find_blend_shape_by_name(shape)
		if k >= 0:
			before[k] = face.get_blend_shape_value(k)
			face.set_blend_shape_value(k, weights[shape])
	for angle in angles:
		for cut in ["real", "no_hair"]:
			var cam := _camera(angle)
			for m in _hair:
				m.visible = cut == "real"
			var stem := "%s_%d_%s" % [expression, int(angle), cut]
			await _grab(cam, stem + ".png")
			await _id(cam, stem + "_id.png", cut == "no_hair")
			for m in _hair:
				m.visible = true
			cam.get_viewport().queue_free()
			_shots.append({"expression": expression, "angle": angle, "cut": cut, "closed": closed, "covered": covered, "weights": weights, "render": stem + ".png", "id": stem + "_id.png"})
	for k in before:
		face.set_blend_shape_value(k, before[k])


func save() -> Error:
	var categories := {}
	for p in _parts:
		var c: Color = _parts[p]["colour"]
		categories[p] = [c.r8, c.g8, c.b8]
	var file := FileAccess.open(_dir.path_join("face.json"), FileAccess.WRITE)
	if file == null:
		return FileAccess.get_open_error()
	file.store_string(JSON.stringify({"format": "tametsume-face-1", "categories": categories, "shots": _shots}))
	return OK
