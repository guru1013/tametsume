# Built-in reference clips

`ual_sword_regular_{a,b,c}.clip.json` are Sword_Regular_A, B and C from the **Universal
Animation Library 2 [Standard] by Quaternius** (quaternius.com), released under
**CC0 1.0 Universal** (public domain dedication). Thank you, Quaternius.

They were retargeted onto a VRoid-proportioned humanoid holding a 1.34 m katana (1.04 m grip to
tip, 0.30 m grip to butt) and sampled at 60 fps of clip time, in the `tametsume-clip-1` format:
rotations are world turns from the T-pose, so they fit any body; `hips` keeps the clip's own
root travel; `check` gives the blade direction each frame. Hits: A 0.255 s, B 0.272 s,
C 0.666 s.

`tametsume compare mine.clip.json ual:sword_a` and `tametsume ual:sword_b` use them by name.

Each file says it is a `katana_cut` with `"checks": {"off": ["foot_slide"]}`: the source moves the
front foot in a glide (slide-step) rather than a lifted step, A 112 cm over the clip, C 82, B 9.
It is the source's style, not a retarget error, so they are not judged for it.
