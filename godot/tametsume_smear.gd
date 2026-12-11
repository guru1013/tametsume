class_name TametsumeSmear
extends MeshInstance3D
## Draws a clip's smears (clip.json `smears`) as anime does on the frames a blow crosses: the
## blade's sweep as a sheet from part way up the blade to its tip, where it was to where it is,
## and a fist or foot as a streak tapering back along the frames it crossed. Add it under the node the
## character's skeleton is posed in, and each frame call `update(clip, clip.clip_time(played))`.

## Colour of the smear; its alpha is the strength on the frame it is made. It is added to
## what is behind it, as light: a slash glows rather than greys over the scene.
var color := Color(0.55, 0.85, 1.0, 0.9)
## Where along the blade the sheet starts, from the hand (0) to the tip (1).
var inner := 0.35
## Width of a fist's or foot's streak at its head, in metres.
var width := 0.16
## Frames a smear stays, fading, after the one it was made on.
var linger := 2.0
## Steps each frame's sheet is bent through, following the tip's arc about the hand.
var bend := 4
## Draw hands and feet too. By default only when the clip never smears a weapon: beside a
## blade's sheet, streaks off the fists and feet read as debris.
var limbs := -1
var _skel: Skeleton3D


func _init(skel: Skeleton3D) -> void:
	_skel = skel
	mesh = ImmediateMesh.new()
	var mat := StandardMaterial3D.new()
	mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	mat.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	mat.blend_mode = BaseMaterial3D.BLEND_MODE_ADD
	mat.no_depth_test = false
	mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	mat.vertex_color_use_as_albedo = true
	material_override = mat
	cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF


func update(clip: TametsumeClip, time: float) -> void:
	var im: ImmediateMesh = mesh
	im.clear_surfaces()
	var found: Array = clip.smears_at(time, _skel, linger)
	if found.is_empty(): return
	if limbs < 0:
		limbs = 1
		for s: Dictionary in clip.smears:
			if s["part"] == "weapon_tip":
				limbs = 0
				break
	# The blade's sheet needs the hand at the same frame as the tip.
	var hands := {}
	for s: Dictionary in found:
		if s["part"] == "right_hand": hands[s["frame"]] = s
	var tris := []
	var paths := {}
	for s: Dictionary in found:
		var c := Color(color.r, color.g, color.b, color.a * s["alpha"])
		var clear := Color(c.r, c.g, c.b, 0.0)
		var from: Vector3 = s["from"]
		var to: Vector3 = s["to"]
		if s["part"] == "weapon_tip" and hands.has(s["frame"]):
			var h: Dictionary = hands[s["frame"]]
			var h0: Vector3 = h["from"]
			var h1: Vector3 = h["to"]
			# The blade swings about the hand: its tip goes round an arc, not along the chord,
			# so the sheet is bent through `bend` steps. Clear at the inner edge and where it
			# was, full at the tip where it is.
			var d0 := from - h0
			var d1 := to - h1
			var steps := bend
			for k in steps:
				var u0 := float(k) / steps
				var u1 := float(k + 1) / steps
				var t0 := _swing(h0, h1, d0, d1, u0)
				var t1 := _swing(h0, h1, d0, d1, u1)
				var i0 := h0.lerp(h1, u0).lerp(t0, inner)
				var i1 := h0.lerp(h1, u1).lerp(t1, inner)
				var ca := Color(c.r, c.g, c.b, c.a * lerpf(0.4, 1.0, u0))
				var cb := Color(c.r, c.g, c.b, c.a * lerpf(0.4, 1.0, u1))
				_quad(tris, [i0, t0, t1, i1], [clear, ca, cb, clear])
		elif limbs == 1 or s["part"] == "weapon_tip":
			var part: String = s["part"]
			if not paths.has(part): paths[part] = []
			paths[part].append(s)
	# A fist, foot or a tip without its hand: one streak along the frames it crossed, oldest
	# first, narrowing and fading back to where it started.
	for part: String in paths:
		var run: Array = paths[part]
		run.sort_custom(func(x, y): return x["frame"] < y["frame"])
		var pts: Array = [run[0]["from"]]
		var alphas: Array = [0.0]
		for s: Dictionary in run:
			pts.append(s["to"])
			alphas.append(s["alpha"])
		var n := pts.size()
		for i in n - 1:
			var a: Vector3 = pts[i]
			var b: Vector3 = pts[i + 1]
			var side := (b - a).cross(Vector3.UP)
			if side.length() < 1e-4: side = (b - a).cross(Vector3.RIGHT)
			side = side.normalized() * width * 0.5
			var wa := float(i) / (n - 1)
			var wb := float(i + 1) / (n - 1)
			var ca := Color(color.r, color.g, color.b, color.a * alphas[i] * wa)
			var cb := Color(color.r, color.g, color.b, color.a * alphas[i + 1])
			_quad(tris, [a - side * wa, b - side * wb, b + side * wb, a + side * wa], [ca, cb, cb, ca])
	if tris.is_empty(): return
	im.surface_begin(Mesh.PRIMITIVE_TRIANGLES)
	for v in tris:
		im.surface_set_color(v[1])
		im.surface_add_vertex(v[0])
	im.surface_end()


func _swing(h0: Vector3, h1: Vector3, d0: Vector3, d1: Vector3, u: float) -> Vector3:
	var hand := h0.lerp(h1, u)
	var l := lerpf(d0.length(), d1.length(), u)
	if d0.length() < 1e-4 or d1.length() < 1e-4: return hand + d0.lerp(d1, u)
	var a := d0.normalized()
	var b := d1.normalized()
	if a.dot(b) > 0.9999: return hand + a.lerp(b, u).normalized() * l
	return hand + a.slerp(b, u) * l


func _quad(tris: Array, p: Array, c: Array) -> void:
	for i in [0, 1, 2, 0, 2, 3]:
		tris.append([p[i], c[i]])
