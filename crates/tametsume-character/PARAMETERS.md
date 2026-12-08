# character.toml parameters

Generated from the parameter registry (`tametsume-character params`). Do not edit by hand.

A file needs `name` and then only what differs from the defaults. A value outside `safe` is
accepted with a `beyond_safe` warning; outside `limits` it is an error. `left`/`right` below mean
the character's own.

## [style]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `preset` | standard | standard |  | Base style. Adult proportions only. |
| `reference` | female | female, male |  | Which set of measured drawing proportions the report compares against. |
| `head_height_m` | 0.232 | 0.215..0.25 | 0.2..0.27 | Chin to top of skull, in metres. |

## [face]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `template` | auto | auto, female, generated |  | Face surface: a modelled anime face (auto: for the female reference) or the generated one. The template follows face width, jaw width, chin length, forehead and nose height; cheek, chin point, profile depth, nose size and ridge shape only the generated face. |
| `width` | 0 | -1..1 | -1.5..1.5 | Slender to broad. |
| `cheek` | 0 | -1..1 | -1.5..1.5 | Hollow to full cheeks. |
| `jaw_width` | 0 | -1..1 | -1.5..1.5 | V-shaped to square jaw. |
| `chin_length` | 0 | -1..1 | -1.5..1.5 | Short to long chin. |
| `chin_point` | 0 | -1..1 | -1.5..1.5 | Round to pointed chin. |
| `forehead` | 0 | -1..1 | -1.5..1.5 | Low to high forehead. |
| `profile_depth` | 0 | -1..1 | -1.5..1.5 | Flat to sculpted profile (eye hollow, lips, bridge). |
| `neck_width` | 0 | -1..1 | -1.5..1.5 | Slender to thick neck. |

## [eyes]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `line` | 0.42 | 0.36..0.46 | 0.33..0.49 | Eye centre height, chin to eye over head height. |
| `width` | 0.265 | 0.21..0.3 | 0.16..0.36 | Eye width over face width. |
| `aspect` | 0.68 | 0.36..0.85 | 0.32..1.15 | Open height over eye width. Low is narrow and sharp. |
| `spacing` | 1.12 | 0.9..1.5 | 0.55..1.8 | Gap between inner corners over eye width. |
| `tilt_deg` | 4 | -10..15 | -18..22 | Outer corner raised, degrees. |
| `upper_curve` | 0 | -1..1 | -1.5..1.5 | Flat to round upper lid. Flat also sharpens the outer corner. |
| `lower_curve` | 0 | -1..1 | -1.5..1.5 | Flat to round lower lid. |

## [eyes.iris]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `top_color` | #1f2f6b | #rrggbb |  | Iris colour under the upper lid. |
| `bottom_color` | #5fb7e8 | #rrggbb |  | Iris colour at the bottom. |
| `size` | 0.96 | 0.8..1.08 | 0.55..1.2 | Iris size over eye opening. The upper lid cuts off its top. |
| `aspect` | 0.78 | 0.7..0.92 | 0.55..1.1 | Iris width over iris height. |

## [eyes.pupil]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `size` | 0.42 | 0.2..0.6 | 0.1..0.75 | Pupil over iris. |
| `shape` | oval | oval, round, slit |  | Pupil shape. |

## [eyes.highlight]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `size` | 0.55 | 0.2..0.8 | 0..1 | Size of the main catch light. |
| `count` | 2 | 1..3 | 0..3 | Number of catch lights. |

## [eyes.lash]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `thickness` | 0.8 | 0.2..1.1 | 0..1.2 | Upper lash line weight. |
| `flick` | 0.55 | 0..0.9 | 0..1.2 | Lash tail past the outer corner. |
| `lower` | 0.4 | 0..0.9 | 0..1.2 | Lower lash line weight. |

## [eyes]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `double_lid` | 0.5 | 0..1 | 0..1 | Strength of the crease line above the eye. |

## [eyes.lash]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `color` | #1a1116 | #rrggbb |  | Lash line colour. |

## [brows]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `height` | 0 | -1..1 | -1.5..1.5 | Close to the eye to high. |
| `spacing` | 0 | -1..1 | -1.5..1.5 | Near the centre to apart. |
| `angle_deg` | 4 | -20..20 | -28..28 | Outer end raised (stern) or lowered (worried), degrees. |
| `arch` | 0.4 | 0..1 | 0..1.4 | Straight to arched. |
| `thickness` | 0.28 | 0.15..0.85 | 0.05..1.2 | Stroke weight. |
| `length` | 0 | -1..1 | -1.5..1.5 | Short to long. |
| `color` | #4a3436 | #rrggbb |  | Brow colour. |

## [base]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `eye_size` | 0 | -1..1 | -1.5..1.5 | With `[base]`: smaller to larger eyes. |
| `eye_open` | 0 | -1..1 | -1.5..1.5 | With `[base]`: narrower to taller eyes. |
| `eye_spacing` | 0 | -1..1 | -1.5..1.5 | With `[base]`: eyes closer to wider apart. |
| `eye_height` | 0 | -1..1 | -1.5..1.5 | With `[base]`: eyes and brows lower to higher. |
| `chin_length` | 0 | -1..1 | -1.5..1.5 | With `[base]`: shorter to longer chin. |
| `jaw_width` | 0 | -1..1 | -1.5..1.5 | With `[base]`: narrower to wider jaw. |
| `nose_depth` | 0 | -1..1 | -1.5..1.5 | With `[base]`: flatter to more prominent nose. |
| `hair_length` | 1 | 0.55..1.35 | 0.3..1.8 | With `[base]`: hair below the eyes, shorter to longer. |
| `hair_volume` | 1 | 0.9..1.15 | 0.8..1.35 | With `[base]`: hair closer to the head or fuller. |

## [nose]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `height` | 0 | -1..1 | -1.5..1.5 | Low to high nose tip in profile. |
| `size` | 0 | -1..1 | -1.5..1.5 | Fine to broad. |
| `ridge` | 0 | -1..1 | -1.5..1.5 | Soft to defined bridge. |

## [mouth]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `height` | 0.4 | 0.35..0.65 | 0.25..0.75 | Mouth position, 0 at the nose and 1 at the chin. |
| `width` | 0 | -1..1 | -1.5..1.5 | Small to wide. |
| `corner` | 0 | -1..1 | -1.5..1.5 | Turned down to turned up. |
| `lip_color` | #d9777a | #rrggbb |  | Lip accent colour. |

## [skin]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `color` | #fde6d6 | #rrggbb |  | Skin in light. |
| `shade_color` | #db9c8e | #rrggbb |  | Skin in shadow. |
| `blush` | 0.08 | 0..0.7 | 0..1 | Cheek colour. |

## [hair]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `color` | #4a3550 | #rrggbb |  | Hair in light. |
| `tip_color` | #4a3550 | #rrggbb |  | Hair colour toward the tips; defaults to hair.color. |
| `shade_color` | #2c1d3a | #rrggbb |  | Hair in shadow. |
| `highlight_color` | #9a7fa8 | #rrggbb |  | The ring of light across the hair. |
| `highlight` | 0.7 | 0..1 | 0..1 | Strength of that ring. |
| `volume` | 0 | -1..1 | -1.5..1.5 | Sleek to full. |

## [hair.front]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `preset` | blunt | blunt, parted, swept |  | Fringe cut. |
| `count` | 8 | 5..13 | 1..24 | Number of fringe locks. |
| `length` | 0.46 | 0.2..0.55 | 0.05..0.9 | Fringe tips, head heights below the crown. About 0.46 is the brow. |
| `width` | 0.29 | 0.14..0.36 | 0.05..0.5 | Lock width over face width. |
| `thickness` | 0.22 | 0.1..0.4 | 0.02..0.6 | Lock thickness over its width. |
| `taper` | 0.8 | 0.3..1 | 0..1 | Blunt to pointed tips. |
| `curl` | 0.2 | -1..1 | -1.5..1.5 | Tips bent out (negative) or in. |
| `part` | 0 | -1..1 | -1..1 | Where the parting or sweep sits, -1 character's right to 1 left. |

## [hair.side]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `count` | 3 | 1..4 | 0..8 | Locks in front of each ear. |
| `length` | 0.9 | 0.45..1.4 | 0.2..2.2 | Tips, head heights below the crown. 1 is the chin. |
| `width` | 0.24 | 0.1..0.32 | 0.03..0.45 | Lock width over face width. |
| `thickness` | 0.3 | 0.1..0.5 | 0.02..0.7 | Lock thickness over its width. |
| `taper` | 0.85 | 0.3..1 | 0..1 | Blunt to pointed tips. |
| `curl` | 0.3 | -1..1 | -1.5..1.5 | Tips bent out (negative) or in. |
| `tuck` | 0 | 0..1 | 0..1 | Hair tucked behind the ears: 0 covers them, 1 shows them. |

## [hair.back]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `count` | 11 | 7..17 | 0..30 | Locks around the back. |
| `length` | 1 | 0.65..1.8 | 0.4..2.6 | Tips, head heights below the crown. 1 is the chin. |
| `width` | 0.42 | 0.25..0.55 | 0.1..0.8 | Lock width over face width. |
| `thickness` | 0.18 | 0.08..0.35 | 0.02..0.6 | Lock thickness over its width. |
| `taper` | 0.75 | 0.3..1 | 0..1 | Blunt to pointed tips. |
| `curl` | 0.7 | -1..1 | -1.5..1.5 | Tips flipped out (negative) or tucked in. |

## [outfit]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `color` | #39425e | #rrggbb |  | Colour of the collar shown under the neck. |

## [shading]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `toony` | 0.94 | 0.8..1 | 0..1 | MToon shadingToonyFactor: soft to hard shadow edge. |
| `shift` | 0.1 | -0.2..0.3 | -0.6..0.6 | MToon shadingShiftFactor: more or less of the surface lit. |
| `outline_mm` | 2 | 1..2.6 | 0..3 | Outline width in millimetres. |
| `nose_shadow` | 0 | 0..1 | 0..1 | Painted shadow down one side of the nose; strong in male and dramatic faces. |
| `brow_shadow` | 0.35 | 0..1 | 0..1 | Painted shadow under the inner brows. |
| `face_smoothing` | 1 | 0.8..1 | 0..1 | How far face normals are replaced by a smooth proxy. 0 shades the raw mesh. |

## [base]: correcting a finished VRM

`model = "avatar.vrm"` (VRM 0.x from VRoid) switches to correcting that avatar; paths are
relative to the character file. `hair = "other.vrm"` takes the hair of another file with the
same licence terms, and `drop_hair = [0, 1]` leaves strands out. Only the `base.*` values change
the shape then. Colours repaint the avatar only when written: `hair.color`, `hair.shade_color`,
`eyes.iris.top_color`, `eyes.iris.bottom_color`, `skin.color`, `brows.color`, `eyes.lash.color`,
`outfit.color`; `shading.*` likewise.

## [[hair.strand]]

Extra hand-placed locks (an antenna lock, a long tress). `points` is 2 to 12 entries of
`[x, y, z, width, thickness]` in head heights: x toward the character's left, y up from the chin,
z toward the face. The crown is at y = 1.

```toml
[[hair.strand]]
points = [[0.0, 1.0, 0.05, 0.05, 0.012], [0.02, 1.17, 0.09, 0.03, 0.01], [0.09, 1.19, 0.13, 0.0, 0.0]]
```
