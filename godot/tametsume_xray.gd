## Takes the pictures `tametsume xray` judges a see-through pass from: at one tick, from the game's
## own camera, the frame with the pass on and with it off, and an ID picture with each part of the
## character in a flat colour, without a wall and with a wall at each distance asked for.
##
##   var probe := preload("res://addons/tametsume/tametsume_xray.gd").new()
##   add_child(probe)
##   probe.setup(camera, "user://xray")
##   probe.category("body", [body_mesh], Color(1, 0, 0))
##   probe.category("clothing", [skirt, sleeves], Color(0, 0, 1))
##   probe.category("outline", [outline_mesh], Color(1, 1, 0))
##   probe.category("glow", [orb_ring], Color(0, 1, 0), true)   # left out of the pass on purpose
##   probe.pass_owner(body_material)    # a material whose next_pass is the see-through pass
##   ...
##   get_tree().paused = true           # the pose must not move between the pictures
##   await probe.shoot(tick, "field", [0.4, 1.2])
##   get_tree().paused = false
##   ...
##   probe.save()                       # writes probe.json beside the pictures
##
## Give the probe `process_mode = PROCESS_MODE_ALWAYS` so it runs while the game is paused. A
## game that switches its pass another way passes `toggle`, a Callable taking `on: bool`.
extends Node

var _camera: Camera3D
var _dir := "user://xray"
var _categories := {}
var _excluded: Array[String] = []
var _owners: Array[Material] = []
var _stash := {}
var toggle: Callable
var _shots: Array = []
const ID_LAYER := 20


func setup(camera: Camera3D, dir := "user://xray") -> void:
	_camera = camera
	_dir = dir
	DirAccess.make_dir_recursive_absolute(ProjectSettings.globalize_path(dir))
	process_mode = Node.PROCESS_MODE_ALWAYS


## Meshes drawn in one flat colour in the ID picture. `excluded`: the pass leaves them out on
## purpose (an effect, a sheer cloth), so they are not counted as gaps behind a wall.
func category(name: String, meshes: Array, colour: Color, excluded := false) -> void:
	_categories[name] = {"meshes": meshes, "colour": colour}
	if excluded:
		_excluded.append(name)


## A material whose `next_pass` is the see-through pass: switched off by clearing it.
func pass_owner(material: Material) -> void:
	_owners.append(material)


func _pass(on: bool) -> void:
	if toggle.is_valid():
		toggle.call(on)
		return
	for m in _owners:
		if on and _stash.has(m):
			m.next_pass = _stash[m]
		elif not on and m.next_pass != null:
			_stash[m] = m.next_pass
			m.next_pass = null


func _grab(file: String) -> void:
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	var image := _camera.get_viewport().get_texture().get_image()
	image.save_png(_dir.path_join(file))


func _wall(distance: float) -> MeshInstance3D:
	var wall := MeshInstance3D.new()
	var box := BoxMesh.new()
	box.size = Vector3(50, 50, 0.02)
	wall.mesh = box
	var m := StandardMaterial3D.new()
	m.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	m.albedo_color = Color(0.35, 0.35, 0.35)
	wall.material_override = m
	_camera.get_tree().root.add_child(wall)
	wall.global_transform = _camera.global_transform * Transform3D(Basis(), Vector3(0, 0, -distance))
	return wall


## The ID picture: only the categories, each unlit in its colour, on black.
func _id(file: String) -> void:
	var saved := {}
	for name in _categories:
		var flat := StandardMaterial3D.new()
		flat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
		flat.albedo_color = _categories[name]["colour"]
		for mesh in _categories[name]["meshes"]:
			var g: GeometryInstance3D = mesh
			saved[g] = [g.material_override, g.layers]
			g.material_override = flat
			g.layers = 1 << (ID_LAYER - 1)
	var mask := _camera.cull_mask
	var env := _camera.environment
	var black := Environment.new()
	black.background_mode = Environment.BG_COLOR
	black.background_color = Color.BLACK
	_camera.cull_mask = 1 << (ID_LAYER - 1)
	_camera.environment = black
	await _grab(file)
	_camera.cull_mask = mask
	_camera.environment = env
	for g in saved:
		g.material_override = saved[g][0]
		g.layers = saved[g][1]


## The pictures of one tick: without a wall, then with one at each distance (m). The ticks the
## bones and the skin were last updated for may be given, so a shot of mismatched clocks is held.
func shoot(tick: int, camera_name := "", walls := [0.4], bones_tick := -1, skin_tick := -1) -> void:
	var stem := "%s_%d" % [camera_name if camera_name != "" else "cam", tick]
	await _id(stem + "_id.png")
	for wall_at in [null] + walls:
		var tag: String = stem + ("" if wall_at == null else "_wall%d" % int(round(wall_at * 100)))
		var wall: MeshInstance3D = null if wall_at == null else _wall(wall_at)
		_pass(true)
		await _grab(tag + "_on.png")
		_pass(false)
		await _grab(tag + "_off.png")
		_pass(true)
		if wall != null:
			wall.queue_free()
		var shot := {"tick": tick, "camera": camera_name, "on": tag + "_on.png", "off": tag + "_off.png", "id": stem + "_id.png"}
		if wall_at != null:
			shot["wall"] = wall_at
		if bones_tick >= 0 and skin_tick >= 0:
			shot["bones_tick"] = bones_tick
			shot["skin_tick"] = skin_tick
		_shots.append(shot)


func save() -> Error:
	var categories := {}
	for name in _categories:
		var c: Color = _categories[name]["colour"]
		categories[name] = [c.r8, c.g8, c.b8]
	var file := FileAccess.open(_dir.path_join("probe.json"), FileAccess.WRITE)
	if file == null:
		return FileAccess.get_open_error()
	file.store_string(JSON.stringify({"format": "tametsume-xray-1", "categories": categories, "excluded": _excluded, "shots": _shots}))
	return OK
