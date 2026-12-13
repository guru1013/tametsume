class_name TametsumeRecord
extends RefCounted
## Records what the game showed, tick by tick, as a tametsume clip.json with a `record` table:
## the pose on screen after every blend, layer, spring and IK, where the game moved the character,
## the clips it asked for and the ones it drew, its events, and the lowest point of each skinned
## shoe. `tametsume record.clip.json` then judges the pose the player saw, with the record beside
## each warning.
##
##     var rec := TametsumeRecord.new($Model/Skeleton3D, self)
##     rec.watch($Model/AnimationPlayer)        # or call rec.layer(...) for what an AnimationTree draws
##     rec.prop($Model/Skeleton3D/Hand/Sword)   # the held prop, measured from its own mesh
##     rec.node("shield", $IceShield)           # anything else the player sees move: effects, a book
##     rec.face($Model/Face)                    # the blend shapes of the face mesh
##     # every 60 Hz tick, after the animation, the IK and the springs have run:
##     rec.request("combo_1")                   # each animation the game asks for, in order
##     rec.event("hit")                         # hit, stop, air, land, release, ...
##     rec.hold("left", 0.08)                   # the left hand is to be on the prop within 0.08 s
##     rec.release("left")                      # and is let go on purpose
##     rec.capture(game_time)
##     rec.save("user://combo.record.clip.json")

const NAMES := ["J_Bip_C_Hips", "J_Bip_C_Spine", "J_Bip_C_Chest", "J_Bip_C_UpperChest", "J_Bip_C_Neck", "J_Bip_C_Head",
	"J_Bip_L_Shoulder", "J_Bip_L_UpperArm", "J_Bip_L_LowerArm", "J_Bip_L_Hand", "J_Bip_R_Shoulder", "J_Bip_R_UpperArm",
	"J_Bip_R_LowerArm", "J_Bip_R_Hand", "J_Bip_L_UpperLeg", "J_Bip_L_LowerLeg", "J_Bip_L_Foot", "J_Bip_L_ToeBase",
	"J_Bip_R_UpperLeg", "J_Bip_R_LowerLeg", "J_Bip_R_Foot", "J_Bip_R_ToeBase",
	"J_Bip_L_Thumb1", "J_Bip_L_Thumb2", "J_Bip_L_Thumb3", "J_Bip_L_Index1", "J_Bip_L_Index2", "J_Bip_L_Index3",
	"J_Bip_L_Middle1", "J_Bip_L_Middle2", "J_Bip_L_Middle3", "J_Bip_L_Ring1", "J_Bip_L_Ring2", "J_Bip_L_Ring3",
	"J_Bip_L_Little1", "J_Bip_L_Little2", "J_Bip_L_Little3",
	"J_Bip_R_Thumb1", "J_Bip_R_Thumb2", "J_Bip_R_Thumb3", "J_Bip_R_Index1", "J_Bip_R_Index2", "J_Bip_R_Index3",
	"J_Bip_R_Middle1", "J_Bip_R_Middle2", "J_Bip_R_Middle3", "J_Bip_R_Ring1", "J_Bip_R_Ring2", "J_Bip_R_Ring3",
	"J_Bip_R_Little1", "J_Bip_R_Little2", "J_Bip_R_Little3"]

## The name the record carries.
var name := "record"
## The kind it is judged as.
var kind := "playback"
## Height of the floor in the world.
var floor_y := 0.0
## What the character holds, as clip.json `weapon` writes it (`{"kind": "sword", "length": 0.8,
## "handle": 0.25}`); empty: nothing, and no weapon check is made.
var weapon: Dictionary = {}

var _skel: Skeleton3D
var _root: Node3D
var _bones: Array[int] = []
var _names: Array[String] = []
var _turned := false
var _rest_hips: Vector3
var _player: AnimationPlayer
var _playing := ""
var _before := ""
var _switched := 0
var _requests: Array[String] = []
var _events: Array[String] = []
var _layers: Array = []
var _hashes := {}
## Per foot: [[skin, mesh instance, vertex, bones, weights], ...].
var _soles := [[], []]
var _rotations: Array = []
var _hips: Array = []
var _roots: Array = []
var _ticks: Array = []
var _sole_rows: Array = []
var _prop: Node3D
## The prop's long axis in its own space: from, to.
var _prop_ends: Array = []
var _prop_range := Vector2(NAN, NAN)
var _prop_rows: Array = []
var _nodes := {}
var _node_rows := {}
var _faces: Array[MeshInstance3D] = []
var _face_rows := {}
var _ground_now := 0.0
var _ground_rows: Array = []
var _ground_given := false
var _camera: Camera3D
var _camera_rows: Array = []
var _strands := {}
var _strand_rows := {}
var _ghosts := {}
var _ghost_rows := {}
var strand_rest := 0


## `root` is the node the game moves and turns: its place and yaw are recorded apart from the
## pose. With no meshes found the soles are left out and the report says so.
func _init(skel: Skeleton3D, root: Node3D = null) -> void:
	_skel = skel
	_root = root if root != null else skel
	_turned = TametsumeClip.faces_back(skel)
	for n: String in NAMES:
		var b := TametsumeClip.find_bone(skel, n)
		if b >= 0:
			_bones.append(b)
			_names.append(n)
	_rest_hips = skel.get_bone_global_rest(_bones[0]).origin
	_find_soles(skel.get_parent() if skel.get_parent() != null else skel)


## Read the clip an AnimationPlayer draws on every capture. Its cross-fades cannot be read, so
## each layer says instead which clip came before and how long ago the switch was.
func watch(player: AnimationPlayer) -> void:
	_player = player
	# A .glb imported at Godot's default 30 fps has lost every other frame of a 60 Hz clip: hardly
	# any two keys are then a 60th of a second apart (the last key of a clip may still be).
	var gaps := 0
	var fine := 0
	for name in player.get_animation_list():
		var a := player.get_animation(name)
		for t in a.get_track_count():
			for k in a.track_get_key_count(t) - 1:
				gaps += 1
				if a.track_get_key_time(t, k + 1) - a.track_get_key_time(t, k) < 1.5 / 60.0:
					fine += 1
	if gaps > 20 and fine < gaps * 0.1:
		push_warning("hardly any keys a 60th of a second apart (%d of %d): the clips were imported below 60 fps and lost frames. Set the .glb's animation/fps to 60 (Import dock, or [importer_defaults] scene={\"animation/fps\": 60} in project.godot)" % [fine, gaps])


## The prop the hands hold, as drawn: its ends are the ends of its meshes' long axis, measured
## in its own space the first time it is captured. `from` and `to`, metres along that axis from
## the node's origin, keep only part of it (the handle).
func prop(node: Node3D, from := NAN, to := NAN) -> void:
	_prop = node
	_prop_ends = []
	_prop_range = Vector2(from, to)


## From this tick the hand (`left`, `right`, `both`) is to be on the prop, reaching it within
## `within` seconds: a hand that then leaves it is `hand_off_prop`, one late `late_regrip`.
func hold(hand: String, within := 0.1) -> void:
	_events.append("hold:%s:%.3f" % [hand, within])


## From this tick the hand is free on purpose.
func release(hand: String) -> void:
	_events.append("release:" + hand)


## Another thing the player sees move, recorded each tick as `[x, y, z, fx, fy, fz, ux, uy, uz,
## shown]` in the world (its front -Z and top +Y, and 1 while visible): an effect's centre and
## tilt, a shield, a spellbook, a projectile.
func node(label: String, what: Node3D) -> void:
	_nodes[label] = what
	if not _node_rows.has(label):
		# Ticks before it was named, as not shown.
		var empty := []
		for i in _rotations.size():
			empty.append([0, 0, 0, 0, 0, -1, 0, 1, 0, 0])
		_node_rows[label] = empty


## An afterimage, or any copy that plays the body's clips with a delay: its player, its skeleton
## and the prop it carries, if any. Recorded each tick: the clip and time it shows, whether it is
## shown, both hands and the prop's ends in the world, so the record lays each copy against the
## body at the moment of the clip it shows (`record.ghosts`) and draws it on the timeline.
func ghost(label: String, player: AnimationPlayer, skel: Skeleton3D, held: Node3D = null) -> void:
	_ghosts[label] = {"player": player, "skel": skel, "prop": held}
	if not _ghost_rows.has(label):
		var empty := []
		for i in _rotations.size():
			empty.append({"clip": "", "time": 0.0, "shown": false, "hands": [[0, 0, 0], [0, 0, 0]], "prop": []})
		_ghost_rows[label] = empty


## A hair strand (or any chain the springs move): the bones from root to tip, recorded each
## tick after the springs have run, with the frame of the bone it hangs from. `side` is the
## game's own word for where it hangs (left, right, back). Bones not found are reported missing.
func strand(label: String, bones: Array[String], side := "") -> void:
	var found: Array[int] = []
	var missing: Array[String] = []
	for b in bones:
		var i := _skel.find_bone(b)
		if i < 0:
			missing.append(b)
		else:
			found.append(i)
	_strands[label] = {"bones": found, "side": side, "missing": missing}
	if not _strand_rows.has(label):
		_strand_rows[label] = []


## The height of the ground under her this tick (a kerb, a step, a slope), above `floor_y`:
## the soles and the feet are judged against it. Say it each tick it changes; it holds until then.
## Never her own height in a jump: the ground is where she would stand.
func ground(height: float) -> void:
	_ground_now = height
	_ground_given = true


## The camera the player sees through: recorded each tick, so the record says whether she was in
## the picture (`off_camera`), where it cut, and where the body was put somewhere in one tick.
## Send `offscreen` in a tick she leaves the view on purpose.
func camera(what: Camera3D) -> void:
	_camera = what


## An effect's age this tick, seconds since it began: `record.effects` gives each one's life, and
## an age that stands still while the game runs (no `stop` event) is `effect_stale`.
func age(label: String, seconds: float) -> void:
	_events.append("age:%s:%.3f" % [label, seconds])


## A mesh whose blend shapes make the face: every shape's weight is recorded each tick.
func face(mesh: MeshInstance3D) -> void:
	_faces.append(mesh)


## An animation the game asked for in this tick, whether or not it is drawn.
func request(clip: String) -> void:
	_requests.append(clip)


## Something the game did in this tick: `hit`, `stop`, `air` (the feet are off the floor),
## `land`, `release`, `cancel`, `teleport` (she was put somewhere else on purpose: the world
## paths after it are laid onto those before), or any name of its own.
func event(what: String) -> void:
	_events.append(what)


## A clip drawn in this tick, when the game blends or layers them itself: `time` in the clip,
## seconds; `resource` the file it came from (its hash is taken once); `mask` the part it drives.
func layer(clip: String, time: float, weight := 1.0, speed := 1.0, resource := "", mask := "full") -> void:
	_layers.append({"clip": clip, "time": time, "weight": weight, "speed": speed, "mask": mask,
		"resource": resource, "hash": _hash(resource)})


## Take the pose on screen now, with what was asked, drawn and done since the last capture.
## Call once per 60 Hz tick, after everything that moves the skeleton has run.
func capture(game_time: float) -> void:
	if _player != null and _player.current_animation != "":
		var now := _player.current_animation
		if now != _playing:
			_before = _playing
			_switched = _rotations.size()
			_playing = now
		var anim := _player.get_animation(now)
		var source := anim.resource_path if anim != null else ""
		layer(now, _player.current_animation_position, 1.0, _player.get_playing_speed(), source)
		if _before != "":
			_layers[-1]["after"] = _before
			_layers[-1]["since"] = (_rotations.size() - _switched) / 60.0
	var row := []
	for b in _bones:
		var q := _skel.get_bone_global_pose(b).basis.get_rotation_quaternion() * _skel.get_bone_global_rest(b).basis.get_rotation_quaternion().inverse()
		if _turned: q = Quaternion(-q.x, q.y, -q.z, q.w)
		row.append([q.x, q.y, q.z, q.w])
	_rotations.append(row)
	var off := (_skel.get_bone_global_pose(_bones[0]).origin - _rest_hips) / _rest_hips.y
	if _turned: off = Vector3(-off.x, off.y, -off.z)
	_hips.append([off.x, off.y, off.z])
	# The model's place and turn in the world; a model facing +Z is the clip turned half round.
	var frame := _frame()
	var forward := -frame.basis.z if not _turned else frame.basis.z
	var yaw := rad_to_deg(atan2(-forward.x, -forward.z))
	_roots.append([frame.origin.x, frame.origin.y - floor_y, frame.origin.z, yaw])
	_ticks.append({"t": game_time, "requests": _requests.duplicate(), "layers": _layers.duplicate(true), "events": _events.duplicate()})
	if not _soles[0].is_empty() and not _soles[1].is_empty():
		_sole_rows.append([_lowest(0), _lowest(1)])
	if _prop != null:
		if _prop_ends.is_empty():
			_measure_prop()
		var a: Vector3 = _prop.global_transform * _prop_ends[0]
		var b: Vector3 = _prop.global_transform * _prop_ends[1]
		_prop_rows.append([a.x, a.y - floor_y, a.z, b.x, b.y - floor_y, b.z])
	for label in _nodes:
		var n: Node3D = _nodes[label]
		var at := [0, 0, 0, 0, 0, -1, 0, 1, 0, 0]
		if is_instance_valid(n) and n.is_inside_tree():
			var g := n.global_transform
			var f := -g.basis.z.normalized()
			var u := g.basis.y.normalized()
			at = [g.origin.x, g.origin.y - floor_y, g.origin.z, f.x, f.y, f.z, u.x, u.y, u.z, 1 if n.is_visible_in_tree() else 0]
		_node_rows[label].append(at)
	_ground_rows.append(_ground_now)
	if _camera != null and is_instance_valid(_camera):
		var c := _camera.global_transform
		var f := -c.basis.z.normalized()
		var u := c.basis.y.normalized()
		var size := _camera.get_viewport().get_visible_rect().size
		_camera_rows.append({"at": [c.origin.x, c.origin.y - floor_y, c.origin.z], "forward": [f.x, f.y, f.z], "up": [u.x, u.y, u.z],
			"fov": _camera.fov if _camera.projection == Camera3D.PROJECTION_PERSPECTIVE else 0.0,
			"size": _camera.size if _camera.projection == Camera3D.PROJECTION_ORTHOGONAL else 0.0,
			"aspect": size.x / maxf(size.y, 1.0), "name": String(_camera.name)})
	# Each strand after the springs: the frame it hangs from, then its points, in the world.
	for label in _strands:
		var chain: Array[int] = _strands[label]["bones"]
		if chain.size() < 2:
			continue
		var parent := _skel.get_bone_parent(chain[0])
		var hang := _skel.global_transform * (_skel.get_bone_global_pose(parent) if parent >= 0 else Transform3D())
		var b := hang.basis.orthonormalized()
		var strand_row := [hang.origin.x, hang.origin.y - floor_y, hang.origin.z, b.x.x, b.x.y, b.x.z, b.y.x, b.y.y, b.y.z, b.z.x, b.z.y, b.z.z]
		for i in chain:
			var p: Vector3 = _skel.global_transform * _skel.get_bone_global_pose(i).origin
			strand_row.append_array([p.x, p.y - floor_y, p.z])
		_strand_rows[label].append(strand_row)
	# Each afterimage: what it shows, where its hands and prop are.
	for label in _ghosts:
		var g: Dictionary = _ghosts[label]
		var ghost_row := {"clip": "", "time": 0.0, "shown": false, "hands": [[0, 0, 0], [0, 0, 0]], "prop": []}
		var gs: Skeleton3D = g["skel"]
		var gp: AnimationPlayer = g["player"]
		if is_instance_valid(gs) and gs.is_inside_tree():
			ghost_row["shown"] = gs.is_visible_in_tree()
			if is_instance_valid(gp):
				ghost_row["clip"] = String(gp.current_animation)
				ghost_row["time"] = gp.current_animation_position
			var hands := []
			for hand_name in ["J_Bip_L_Hand", "J_Bip_R_Hand"]:
				var k := gs.find_bone(hand_name)
				var at: Vector3 = gs.global_transform * gs.get_bone_global_pose(k).origin if k >= 0 else Vector3.ZERO
				hands.append([at.x, at.y - floor_y, at.z])
			ghost_row["hands"] = hands
			var held: Node3D = g["prop"]
			if held != null and is_instance_valid(held) and not _prop_ends.is_empty():
				var a: Vector3 = held.global_transform * _prop_ends[0]
				var e: Vector3 = held.global_transform * _prop_ends[1]
				ghost_row["prop"] = [a.x, a.y - floor_y, a.z, e.x, e.y - floor_y, e.z]
		_ghost_rows[label].append(ghost_row)
	# The face: each shape's weight this tick, the strongest where meshes share a name.
	var tick := _rotations.size() - 1
	var now := {}
	for m in _faces:
		if m.mesh == null:
			continue
		for k in m.get_blend_shape_count():
			var shape := String(m.mesh.get_blend_shape_name(k))
			now[shape] = maxf(now.get(shape, 0.0), m.get_blend_shape_value(k))
	for shape in now:
		if not _face_rows.has(shape) and now[shape] != 0.0:
			var zeros := []
			zeros.resize(tick)
			zeros.fill(0.0)
			_face_rows[shape] = zeros
	for shape in _face_rows:
		_face_rows[shape].append(now.get(shape, 0.0))
	_requests.clear()
	_layers.clear()
	_events.clear()


## Write the record as a clip.json.
func save(path: String) -> Error:
	var skeleton := {}
	for i in _bones.size():
		var p := _skel.get_bone_global_rest(_bones[i]).origin
		if _turned: p = Vector3(-p.x, p.y, -p.z)
		skeleton[_names[i]] = [p.x, p.y, p.z]
	var record := {"root": _roots, "ticks": _ticks}
	if not _sole_rows.is_empty():
		record["soles"] = _sole_rows
	if not _prop_rows.is_empty():
		record["prop"] = _prop_rows
	if not _node_rows.is_empty():
		record["nodes"] = _node_rows
	if not _face_rows.is_empty():
		record["face"] = _face_rows
	if not _camera_rows.is_empty():
		record["camera"] = _camera_rows
	if _ground_given:
		record["ground"] = _ground_rows
	if not _ghost_rows.is_empty():
		record["ghosts"] = _ghost_rows
	if not _strands.is_empty():
		var strands := {}
		for label in _strands:
			strands[label] = {"side": _strands[label]["side"], "missing": _strands[label]["missing"], "rows": _strand_rows[label]}
		record["strands"] = strands
		record["strand_rest"] = strand_rest
	var data := {"format": "tametsume-clip-1", "name": name, "kind": kind, "fps": 60, "hits": [],
		"bones": _names, "rotations": _rotations, "hips": _hips, "skeleton": skeleton, "record": record}
	if not weapon.is_empty():
		data["weapon"] = weapon
	var file := FileAccess.open(path, FileAccess.WRITE)
	if file == null:
		return FileAccess.get_open_error()
	file.store_string(JSON.stringify(data))
	return OK


func _hash(resource: String) -> String:
	var file := resource.get_slice("::", 0)
	if file == "":
		return ""
	if not _hashes.has(file):
		_hashes[file] = FileAccess.get_sha256(file) if FileAccess.file_exists(file) else ""
	return _hashes[file]


# The sole: skinned vertices carried mostly by a foot or its toes, within 3 cm of the lowest of
# them at rest.
func _find_soles(top: Node) -> void:
	var feet := [[TametsumeClip.find_bone(_skel, "J_Bip_L_Foot"), TametsumeClip.find_bone(_skel, "J_Bip_L_ToeBase")],
		[TametsumeClip.find_bone(_skel, "J_Bip_R_Foot"), TametsumeClip.find_bone(_skel, "J_Bip_R_ToeBase")]]
	var found := [[], []]
	var meshes := top.find_children("*", "MeshInstance3D", true, false)
	for index in meshes.size():
		var mi: Node = meshes[index]
		var m := mi as MeshInstance3D
		if m.skin == null or m.mesh == null or m.get_node_or_null(m.skeleton) != _skel:
			continue
		var binds := []
		for i in m.skin.get_bind_count():
			var bound := m.skin.get_bind_name(i)
			binds.append(_skel.find_bone(bound) if bound != &"" else m.skin.get_bind_bone(i))
		for s in m.mesh.get_surface_count():
			var a := m.mesh.surface_get_arrays(s)
			var verts: PackedVector3Array = a[Mesh.ARRAY_VERTEX]
			var bones: PackedInt32Array = a[Mesh.ARRAY_BONES]
			var weights: PackedFloat32Array = a[Mesh.ARRAY_WEIGHTS]
			if verts.is_empty() or bones.is_empty():
				continue
			var per := bones.size() / verts.size()
			for v in verts.size():
				var best := 0
				for k in per:
					if weights[v * per + k] > weights[v * per + best]: best = k
				var bone: int = binds[bones[v * per + best]]
				for side in 2:
					if bone in feet[side]:
						var bw := []
						var ww := []
						for k in per:
							if weights[v * per + k] > 0.0:
								bw.append(bones[v * per + k])
								ww.append(weights[v * per + k])
						found[side].append([m, binds, verts[v], bw, ww, index * 10000000 + s * 1000000 + v])
	for side in 2:
		var rows: Array = found[side]
		if rows.is_empty(): continue
		var lowest := INF
		for r in rows: lowest = minf(lowest, _rest_place(r).y)
		for r in rows:
			if _rest_place(r).y < lowest + 0.03:
				_soles[side].append(r)


func _rest_place(r: Array) -> Vector3:
	var m: MeshInstance3D = r[0]
	var p := Vector3.ZERO
	for k in r[3].size():
		p += (_skel.get_bone_global_rest(r[1][r[3][k]]) * m.skin.get_bind_pose(r[3][k]) * r[2]) * r[4][k]
	return _frame() * p


# The lowest skinned point of a sole now: [x, y above the floor, z, vertex].
func _lowest(side: int) -> Array:
	var best := [0.0, INF, 0.0, -1]
	var frame := _frame()
	for r in _soles[side]:
		var m: MeshInstance3D = r[0]
		var p := Vector3.ZERO
		for k in r[3].size():
			p += (_skel.get_bone_global_pose(r[1][r[3][k]]) * m.skin.get_bind_pose(r[3][k]) * r[2]) * r[4][k]
		p = frame * p
		if p.y - floor_y < best[1]:
			best = [p.x, p.y - floor_y, p.z, r[5]]
	return best


# The skeleton's place in the world (its own transform while it is not yet in a tree).
func _frame() -> Transform3D:
	return _skel.global_transform if _skel.is_inside_tree() else _skel.transform


# The long axis of the prop's meshes, in the prop's own space.
func _measure_prop() -> void:
	var box := AABB()
	var first := true
	var meshes: Array = _prop.find_children("*", "MeshInstance3D", true, false)
	if _prop is MeshInstance3D:
		meshes.append(_prop)
	var inverse := _prop.global_transform.affine_inverse()
	for m: MeshInstance3D in meshes:
		var local := inverse * m.global_transform
		var b := local * m.get_aabb()
		box = b if first else box.merge(b)
		first = false
	var axis := box.get_longest_axis()
	var along := box.get_longest_axis_size()
	var centre := box.get_center()
	var a := centre - axis * along * 0.5
	var b := centre + axis * along * 0.5
	if not is_nan(_prop_range.x):
		a = axis * _prop_range.x
	if not is_nan(_prop_range.y):
		b = axis * _prop_range.y
	_prop_ends = [a, b]
