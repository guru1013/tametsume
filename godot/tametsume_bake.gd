class_name TametsumeBake
extends RefCounted
## Turns a clip into a Godot Animation for one skeleton, so it plays in an AnimationPlayer
## with the engine's own blending. Bake once per character (proportions differ).
##   var anim := TametsumeBake.bake(skeleton, TametsumeClip.load_file(path))
##   ResourceSaver.save(anim, "res://slash.res")

const Clip := preload("tametsume_clip.gd")


static func bake(skel: Skeleton3D, clip: Clip, skeleton_path := "Skeleton3D") -> Animation:
	var anim := Animation.new()
	anim.length = clip.length()
	if clip.looping: anim.loop_mode = Animation.LOOP_LINEAR
	var bones: Array[int] = []
	var tracks: Array[int] = []
	for name: String in clip.bones:
		var bone := Clip.find_bone(skel, name)
		if bone < 0: continue
		var track := anim.add_track(Animation.TYPE_ROTATION_3D)
		anim.track_set_path(track, NodePath("%s:%s" % [skeleton_path, skel.get_bone_name(bone)]))
		if clip.stepped: anim.track_set_interpolation_type(track, Animation.INTERPOLATION_NEAREST)
		bones.append(bone)
		tracks.append(track)
	var hips := bones[0]
	var position := anim.add_track(Animation.TYPE_POSITION_3D)
	anim.track_set_path(position, NodePath("%s:%s" % [skeleton_path, skel.get_bone_name(hips)]))
	# Bones drawn longer than at rest (anime stretch): a position track each. Not scaled by
	# motion_scale, as the bone's own rest offset is already in this skeleton's size.
	var stretched: Array[int] = []
	var stretch_tracks: Array[int] = []
	for name: String in clip.lengths:
		var bone := Clip.find_bone(skel, name)
		if bone < 0: continue
		var track := anim.add_track(Animation.TYPE_POSITION_3D)
		anim.track_set_path(track, NodePath("%s:%s" % [skeleton_path, skel.get_bone_name(bone)]))
		stretched.append(bone)
		stretch_tracks.append(track)
	for i in clip.rotations.size():
		var time: float = i / clip.fps
		clip.apply(skel, time)
		for k in bones.size():
			anim.rotation_track_insert_key(tracks[k], time, skel.get_bone_pose_rotation(bones[k]))
		for k in stretched.size():
			anim.position_track_insert_key(stretch_tracks[k], time, skel.get_bone_pose_position(stretched[k]) / skel.motion_scale)
		# The player multiplies position tracks by motion_scale, which a retargeted
		# skeleton sets to its hips height.
		anim.position_track_insert_key(position, time, skel.get_bone_pose_position(hips) / skel.motion_scale)
	# Expressions: one blend shape track per mesh that has it, found as the skeleton's parent
	# sees it, which is where `skeleton_path` starts from.
	for name: String in clip.face:
		for shape in Clip.find_shapes(skel, name):
			var mesh: MeshInstance3D = shape[0]
			var path := skeleton_path.trim_suffix(String(skel.name)) + String(skel.get_parent().get_path_to(mesh))
			var track := anim.add_track(Animation.TYPE_BLEND_SHAPE)
			anim.track_set_path(track, NodePath("%s:%s" % [path, mesh.mesh.get_blend_shape_name(shape[1])]))
			for i in clip.face[name].size():
				anim.blend_shape_track_insert_key(track, i / clip.fps, clip.face[name][i])
	# Markers show in the animation editor and work with play_section_with_markers().
	if anim.has_method("add_marker"):
		for i in clip.hits.size():
			anim.add_marker("hit_%d" % (i + 1), clip.hits[i])
		if clip.cancel >= 0.0:
			anim.add_marker("cancel", clip.cancel)
	anim.set_meta("hits", clip.data["hits"])
	anim.set_meta("stops", clip.stops)
	anim.set_meta("cancel", clip.cancel)
	return anim
