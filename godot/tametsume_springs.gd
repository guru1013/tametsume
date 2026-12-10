class_name TametsumeSprings
extends RefCounted
## Times a character's spring bones (SpringBoneSimulator3D) to a clip's hits: they hold still
## through each hit-stop, as the body does, then are thrown on with the speed they kept
## (clip.json `accents[].secondary`). A simulator that is only switched off for the stop would
## drop its bones back to their unsimulated pose; this holds them where the stop caught them.
##
##     var springs := TametsumeSprings.new(skeleton, {"hair": hair_sim, "cloth": skirt_sim})
##     # each frame, before the skeleton updates:
##     springs.update(clip, played)
##
## Part names are those of `secondary_push`: "hair", "cloth", "scabbard". The push is given in
## the skeleton's space, so the simulators' external force is taken to be too (the skeleton
## turned with the character, as Godot's SpringBoneSimulator3D does).

var skeleton: Skeleton3D
var simulators: Dictionary
var _bones: Array[int] = []
var _shown := {}
var _base := {}
var _held := false


func _init(skel: Skeleton3D, sims: Dictionary) -> void:
	skeleton = skel
	simulators = sims
	for part in sims:
		var sim: SpringBoneSimulator3D = sims[part]
		for i in sim.get_setting_count():
			var bone := sim.get_end_bone(i)
			var root := sim.get_root_bone(i)
			while bone >= 0:
				if not _bones.has(bone): _bones.append(bone)
				if bone == root: break
				bone = skel.get_bone_parent(bone)
	# The simulated pose can only be read while the skeleton reports it updated.
	skel.skeleton_updated.connect(_seen)


func _seen() -> void:
	if _held: return
	for bone in _bones:
		_shown[bone] = skeleton.get_bone_pose_rotation(bone)


## Call once a frame with the time the game has played, hit-stops included.
func update(clip: TametsumeClip, played: float) -> void:
	var held := clip.secondary_held(played)
	var push := clip.secondary_push(played)
	var turned := TametsumeClip.faces_back(skeleton)
	for part in simulators:
		var sim: SpringBoneSimulator3D = simulators[part]
		var force: Vector3 = push.get(part, Vector3.ZERO)
		if turned: force = Vector3(-force.x, force.y, -force.z)
		sim.external_force = force
		# Switched off, a simulator keeps its state and goes on from it when switched back.
		sim.active = not held
	if held and not _held:
		for bone in _bones:
			_base[bone] = skeleton.get_bone_pose_rotation(bone)
			if _shown.has(bone): skeleton.set_bone_pose_rotation(bone, _shown[bone])
	elif _held and not held:
		for bone in _base:
			skeleton.set_bone_pose_rotation(bone, _base[bone])
	_held = held
