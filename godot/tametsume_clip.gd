class_name TametsumeClip
## A headless `-s` script sees the class name only after one `--import` of the project.
extends RefCounted
## Plays a tametsume `*.clip.json` on a humanoid Skeleton3D: bones named as VRoid names them
## (J_Bip_*) or as Godot's SkeletonProfileHumanoid does (godot-vrm, a retargeted import).
## Each frame stores every bone's rotation away from the T-pose, in skeleton space, for a
## character facing -Z; one facing +Z is detected and the clip is turned to it.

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
## Expression name -> weight per frame.
var face: Dictionary = {}
var rotations: Array = []
var hips: Array = []
## Bone name -> per-frame length as a multiple of rest (anime stretch); usually empty.
var lengths: Dictionary = {}
## Per-frame grip-to-tip length as a multiple of the weapon's (anime stretch); empty if never.
var blade_lengths: Array = []
## Per hit: camera shake, flash and the throw of hair and cloth (clip.json `accents`).
var accents: Array = []
## Per frame where a hand, foot or the weapon tip crosses more than 10 cm: where it was and
## where it is (clip.json `smears`), for the game to draw a smear.
var smears: Array = []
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
	clip.face = json.get("face", {})
	clip.rotations = json["rotations"]
	clip.hips = json["hips"]
	clip.lengths = json.get("lengths", {})
	clip.accents = json.get("accents", [])
	clip.smears = json.get("smears", [])
	var blade = json.get("blade_lengths")
	clip.blade_lengths = blade if blade is Array else []
	return clip


func length() -> float:
	return (rotations.size() - 1) / fps


func apply(skel: Skeleton3D, time: float) -> void:
	var at := clampf(time * fps, 0.0, rotations.size() - 1.0)
	var a := int(at)
	var b := mini(a + 1, rotations.size() - 1)
	var k := 0.0 if stepped else at - a
	var turned := faces_back(skel)
	for name: String in face:
		var weight := lerpf(face[name][a], face[name][b], k)
		for shape in find_shapes(skel, name):
			shape[0].set_blend_shape_value(shape[1], weight)
	for i in bones.size():                      # parents come before children
		var bone := find_bone(skel, bones[i])
		if bone < 0: continue
		var delta := _quat(rotations[a][i]).slerp(_quat(rotations[b][i]), k)
		if turned: delta = Quaternion(-delta.x, delta.y, -delta.z, delta.w)
		var parent := skel.get_bone_parent(bone)
		var above := skel.get_bone_global_pose(parent).basis.get_rotation_quaternion() if parent >= 0 else Quaternion.IDENTITY
		var rest := skel.get_bone_global_rest(bone).basis.get_rotation_quaternion()
		skel.set_bone_pose_rotation(bone, above.inverse() * (delta * rest))
		if lengths.has(bones[i]):
			var stretch := lerpf(lengths[bones[i]][a], lengths[bones[i]][b], k)
			skel.set_bone_pose_position(bone, skel.get_bone_rest(bone).origin * stretch)
		elif i != 0:
			# A clip played before may have left this bone drawn long.
			skel.set_bone_pose_position(bone, skel.get_bone_rest(bone).origin)
		if i == 0:
			var offset := _vec(hips[a]).lerp(_vec(hips[b]), k) * skel.get_bone_global_rest(bone).origin.y
			if turned: offset = Vector3(-offset.x, offset.y, -offset.z)
			var frame := skel.get_bone_global_pose(parent) if parent >= 0 else Transform3D.IDENTITY
			skel.set_bone_pose_position(bone, frame.affine_inverse() * (skel.get_bone_global_rest(bone).origin + offset))



## How much longer than it is to draw the blade at `time`: scale the weapon mesh along its
## grip-to-tip axis by this, from the grip. 1 when the clip never stretches it.
func blade_length(time: float) -> float:
	if blade_lengths.is_empty(): return 1.0
	var at := clampf(time * fps, 0.0, blade_lengths.size() - 1.0)
	var a := int(at)
	var b := mini(a + 1, blade_lengths.size() - 1)
	return lerpf(blade_lengths[a], blade_lengths[b], 0.0 if stepped else at - a)


## The accents below take `played`: seconds since the clip started as the game plays it, each
## hit-stop included. Pose the body at `clip_time(played)`: it holds on each hit for its stop.

## The clip's own time at `played`, held on each hit for its hit-stop (`accents[i].stop`).
## The smears to draw at clip time `time` (pose time: `clip_time(played)`, so a smear caught by
## a hit-stop stays on screen through it): each `{part, frame, from, to, base_from, base_to,
## blow, alpha}`, positions in the character's space as `apply` poses it (`base_*`, the other
## end of what sweeps, and `blow`, whether it lands a hit, are missing in older clips). A smear is drawn full on the frame it was made and
## fades over the `linger` frames after.
func smears_at(time: float, skel: Skeleton3D, linger: float = 2.0) -> Array:
	var now := time * fps
	var turned := faces_back(skel)
	var out := []
	for s: Dictionary in smears:
		var age: float = now - float(s["frame"])
		if age < -0.5 or age > linger + 0.5: continue
		var e := {"part": s["part"], "frame": s["frame"], "blow": s.get("blow", true), "alpha": clampf(1.0 - maxf(age, 0.0) / (linger + 1.0), 0.0, 1.0)}
		for key in ["from", "to", "base_from", "base_to"]:
			if not s.has(key): continue
			var v := _vec(s[key])
			e[key] = Vector3(-v.x, v.y, -v.z) if turned else v
		out.append(e)
	return out


## Where a weapon that floats by the right hand (`[weapon] floats`) is at clip time `time`,
## in the character's space as `apply` poses it: its origin and its turn, the weapon's front
## along the basis' -Z and its top along +Y. Identity when the clip has no floating weapon.
func floating_at(time: float, skel: Skeleton3D) -> Transform3D:
	var fl = data.get("floats")
	if not fl is Dictionary: return Transform3D.IDENTITY
	var count: int = fl["at"].size()
	var t := clampf(time * fps, 0.0, count - 1.0)
	var a := int(t)
	var b := mini(a + 1, count - 1)
	var x := 0.0 if stepped else t - a
	var turned := faces_back(skel)
	var pick := func(key: String) -> Vector3:
		var v := _vec(fl[key][a]).lerp(_vec(fl[key][b]), x)
		return Vector3(-v.x, v.y, -v.z) if turned else v
	var at: Vector3 = pick.call("at")
	var front: Vector3 = pick.call("facing").normalized()
	var up: Vector3 = pick.call("up").normalized()
	return Transform3D(Basis.looking_at(front, up), at)


func clip_time(played: float) -> float:
	var held := 0.0
	for a in accents:
		var at: float = a["t"] + held
		if played < at: break
		if played < at + a["stop"]: return a["t"]
		held += a["stop"]
	return played - held

## When each accent begins in played time: its clip time plus the hit-stops before it.
func _began(a: Dictionary) -> float:
	var held := 0.0
	for b in accents:
		if b["t"] >= a["t"]: break
		held += b["stop"]
	return a["t"] + held

## The camera offset the hits and landings ask for at `played`, in the character's space: add it
## to the camera, turned as the character is. It starts on the hit and shakes through the stop.
func shake(played: float) -> Vector3:
	var out := Vector3.ZERO
	for a in accents:
		var since: float = played - _began(a)
		if since < 0.0: continue
		var s: Dictionary = a["shake"]
		var d: Array = s["direction"]
		var size: float = s["amplitude_m"] * exp(-since / s["decay_s"]) * cos(TAU * s["hz"] * since)
		out += Vector3(d[0], d[1], -d[2]) * size
	return out

## True while a hit-stop holds what hangs from the body (`secondary.hold_s`): freeze the spring
## bones and cloth then, as the body is frozen.
func secondary_held(played: float) -> bool:
	for a in accents:
		var since: float = played - _began(a)
		if since >= 0.0 and since < a["secondary"]["hold_s"]: return true
	return false

## The push on what hangs from the body at `played`, by part ("hair", "cloth", "scabbard"): each
## hit's thrown velocity (m/s, character space) from the end of its hit-stop, fading over
## `fade` seconds. Add it to a spring bone simulator's external force, or to cloth's wind: it
## gives back the speed they would have kept had they not been frozen with the body, and the
## throw of the body stopping dead.
func secondary_push(played: float, fade: float = 0.1) -> Dictionary:
	var out := {}
	for a in accents:
		var s: Dictionary = a["secondary"]
		var since: float = played - _began(a) - s["hold_s"]
		if since < 0.0: continue
		var parts: Dictionary = s.get("parts", {"hair": s["velocity"], "cloth": s["velocity"], "scabbard": s["velocity"]})
		for part in parts:
			var v: Array = parts[part]
			out[part] = out.get(part, Vector3.ZERO) + Vector3(v[0], v[1], -v[2]) * exp(-since / fade)
	return out

## How bright an impact flash is at `played`, 0 to 1: full on the hit's first frame, fading over
## its `flash.frames`.
func flash(played: float) -> float:
	var out := 0.0
	for a in accents:
		var frames: float = a["flash"]["frames"]
		var since: float = (played - _began(a)) * 60.0
		if frames > 0.0 and since >= 0.0 and since < frames:
			out = maxf(out, 1.0 - since / frames)
	return out

## VRoid's blend shapes behind the VRM preset names.
const VROID := {
	"happy": "Fcl_ALL_Joy", "angry": "Fcl_ALL_Angry", "sad": "Fcl_ALL_Sorrow", "relaxed": "Fcl_ALL_Fun",
	"surprised": "Fcl_ALL_Surprised", "neutral": "Fcl_ALL_Neutral", "aa": "Fcl_MTH_A", "ih": "Fcl_MTH_I",
	"ou": "Fcl_MTH_U", "ee": "Fcl_MTH_E", "oh": "Fcl_MTH_O", "blink": "Fcl_EYE_Close",
	"blinkLeft": "Fcl_EYE_Close_L", "blinkRight": "Fcl_EYE_Close_R",
}


## [mesh, blend shape index] for every mesh beside this skeleton that has the expression,
## under its own name or VRoid's.
static func find_shapes(skel: Skeleton3D, name: String) -> Array:
	var out := []
	var top: Node = skel.get_parent() if skel.get_parent() else skel
	for mesh: MeshInstance3D in top.find_children("*", "MeshInstance3D", true, false):
		var index := _shape(mesh, name)
		if index < 0 and VROID.has(name):
			index = _shape(mesh, VROID[name])
		if index >= 0:
			out.append([mesh, index])
	return out


## A shape called `wanted`, or ending in it after a model's own prefix.
static func _shape(mesh: MeshInstance3D, wanted: String) -> int:
	var names: Array = mesh.get_meta("tametsume_shapes", [])
	for i in mesh.get_blend_shape_count():
		var name: String = names[i] if i < names.size() else String(mesh.mesh.get_blend_shape_name(i))
		if name == wanted or name.ends_with("_" + wanted) or name.ends_with("." + wanted):
			return i
	return -1


## VRoid writes blend shape names where Godot's glTF reader does not look, so they arrive as
## `morph_0`... Without an add-on that restores them, call this once with the model's file.
static func name_shapes(skel: Skeleton3D, model_path: String) -> void:
	var bytes := FileAccess.get_file_as_bytes(model_path)
	if bytes.size() < 20: return
	var json: Variant = JSON.parse_string(bytes.slice(20, 20 + bytes.decode_u32(12)).get_string_from_utf8())
	if not json is Dictionary: return
	for entry: Dictionary in json.get("meshes", []):
		var names: Array = entry["primitives"][0].get("extras", {}).get("targetNames", [])
		if names.is_empty(): continue
		for mesh: MeshInstance3D in skel.get_parent().find_children("*", "MeshInstance3D", true, false):
			if mesh.get_blend_shape_count() == names.size():
				mesh.set_meta("tametsume_shapes", names)


## The bone of this skeleton that a clip's J_Bip name means, or -1.
static func find_bone(skel: Skeleton3D, name: String) -> int:
	var bone := skel.find_bone(name)
	return bone if bone >= 0 else skel.find_bone(humanoid_name(name))


## J_Bip_L_Thumb1 -> LeftThumbMetacarpal, as SkeletonProfileHumanoid calls it.
static func humanoid_name(name: String) -> String:
	var parts := name.trim_prefix("J_Bip_").split("_")
	if parts.size() != 2: return name
	var side: String = {"L": "Left", "R": "Right"}.get(parts[0], "")
	var part: String = parts[1]
	var number := part.right(1)
	if number.is_valid_int():
		part = part.left(-1)
		var segments := ["Metacarpal", "Proximal", "Distal"] if part == "Thumb" else ["Proximal", "Intermediate", "Distal"]
		return side + part + segments[number.to_int() - 1]
	return side + ("Toes" if part == "ToeBase" else part)


## A VRM 1.0 character faces +Z, so its right hand is toward -X.
static func faces_back(skel: Skeleton3D) -> bool:
	var left := find_bone(skel, "J_Bip_L_Hand")
	var right := find_bone(skel, "J_Bip_R_Hand")
	if left < 0 or right < 0: return false
	return skel.get_bone_global_rest(right).origin.x < skel.get_bone_global_rest(left).origin.x


static func _quat(v: Array) -> Quaternion:
	return Quaternion(v[0], v[1], v[2], v[3]).normalized()


static func _vec(v: Array) -> Vector3:
	return Vector3(v[0], v[1], v[2])
