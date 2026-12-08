class_name TametsumeClip
## A headless `-s` script sees the class name only after one `--import` of the project.
extends RefCounted
## Plays a tametsume `*.clip.json` on a VRoid (J_Bip) Skeleton3D.
## Each frame stores every bone's rotation away from the T-pose, in skeleton space.

var fps := 60.0
var hits: Array = []
## Combo: seconds at which the next attack may take over (negative: not cancellable).
var cancel := -1.0
## Suggested hit-stop (seconds) for each entry of `hits`; the game applies it when a blow lands.
var stops: Array = []
## Limited animation: frames are shown as drawn, with no blending between them.
var stepped := false
## The last frame is the first again.
var looping := false
var bones: Array = []
var rotations: Array = []
var hips: Array = []
var data: Dictionary


static func load_file(path: String) -> TametsumeClip:
	var json: Variant = JSON.parse_string(FileAccess.get_file_as_string(path))
	if not json is Dictionary or json.get("format") != "tametsume-clip-1":
		push_error("not a tametsume clip: " + path)
		return null
	var clip := TametsumeClip.new()
	clip.data = json
	clip.fps = json["fps"]
	clip.hits = json["hits"]
	clip.stops = json.get("stops", [])
	clip.stepped = json.get("stepped", false)
	clip.looping = json.get("loop", false)
	if json.get("cancel") != null:
		clip.cancel = json["cancel"]
	clip.bones = json["bones"]
	clip.rotations = json["rotations"]
	clip.hips = json["hips"]
	return clip


func length() -> float:
	return (rotations.size() - 1) / fps


func apply(skel: Skeleton3D, time: float) -> void:
	var at := clampf(time * fps, 0.0, rotations.size() - 1.0)
	var a := int(at)
	var b := mini(a + 1, rotations.size() - 1)
	var k := 0.0 if stepped else at - a
	for i in bones.size():                      # parents come before children
		var bone := skel.find_bone(bones[i])
		if bone < 0: continue
		var delta := _quat(rotations[a][i]).slerp(_quat(rotations[b][i]), k)
		var parent := skel.get_bone_parent(bone)
		var above := skel.get_bone_global_pose(parent).basis.get_rotation_quaternion() if parent >= 0 else Quaternion.IDENTITY
		var rest := skel.get_bone_global_rest(bone).basis.get_rotation_quaternion()
		skel.set_bone_pose_rotation(bone, above.inverse() * (delta * rest))
		if i == 0:
			var offset := _vec(hips[a]).lerp(_vec(hips[b]), k) * skel.get_bone_global_rest(bone).origin.y
			var frame := skel.get_bone_global_pose(parent) if parent >= 0 else Transform3D.IDENTITY
			skel.set_bone_pose_position(bone, frame.affine_inverse() * (skel.get_bone_global_rest(bone).origin + offset))


static func _quat(v: Array) -> Quaternion:
	return Quaternion(v[0], v[1], v[2], v[3]).normalized()


static func _vec(v: Array) -> Vector3:
	return Vector3(v[0], v[1], v[2])
