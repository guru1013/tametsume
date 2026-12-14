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
| `line` | 0.385 | 0.36..0.46 | 0.33..0.49 | Eye centre height, chin to eye over head height. |
| `width` | 0.265 | 0.21..0.3 | 0.16..0.36 | Eye width over face width. |
| `aspect` | 0.68 | 0.36..0.85 | 0.32..1.15 | Open height over eye width. Low is narrow and sharp. |
| `spacing` | 1.12 | 0.9..1.5 | 0.55..1.8 | Gap between inner corners over eye width. |
| `tilt_deg` | 4 | -10..15 | -18..22 | Outer corner raised, degrees. |
| `over_hair` | 0 | 0..0.08 | 0..0.12 | Metres: the eyes and brows are drawn over a fringe that lies at most this far in front of them, as anime games draw them, so bangs may come down over the eyes; 0 off. |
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
| `scale` | 1 | 0.6..1.8 | 0.3..2.5 | With `[base]`: the EyeHighlight texture repainted as one soft blob high on each iris, 1 about a third of the iris across, and a second below (`second`). |
| `second` | 0.4 | 0..0.6 | 0..1 | With `[base]` and `scale`: the second catch light, low across the iris, this times the first; 0 none. |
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
| `lash_weight` | 0 | 0..1 | 0..1.6 | With `[base]`: the upper lid line grown upward in its texture, most in the middle of the eye; 1 about twice as thick there. |
| `lash_flick` | 0 | 0..1 | 0..1.6 | With `[base]`: a tapering stroke out and up from the lid line's outer end; 1 about a quarter of the eye's width. |
| `iris_ring` | 0 | 0..1 | 0..1 | With `[base]`: a dark band inside the iris outline; 1 takes it to about a sixth of its brightness. |
| `brow_thickness` | 1 | 0.4..1.2 | 0.25..1.6 | With `[base]`: brow strokes thinner or thicker across, keeping their length. |
| `mouth_length` | 1 | 0.5..1.2 | 0.3..1.5 | With `[base]`: the mouth line painted on the face skin, shorter or longer. |
| `mouth_thickness` | 1 | 0.5..1.2 | 0.3..1.5 | With `[base]`: the mouth line thinner or thicker. |
| `nose_size` | 1 | 0.4..1.2 | 0.2..1.5 | With `[base]`: the nose mark painted on the face skin, smaller or larger. |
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
| `length` | 0.48 | 0.2..0.55 | 0.05..0.9 | Fringe tips, head heights below the crown. About 0.48 is the brow. |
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
| `color` | #39425e | #rrggbb |  | Colour of the collar shown under the neck. With `[base]`: the `Tops` texture is shifted to it. |
| `shade_color` | #2a3048 | #rrggbb |  | With `[base]`: the `Tops` colour in shade. Written as the MToon `_ShadeColor`, a multiplier: this colour over the texture's median. |

## [outfit.legwear]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `color` | #3c3c42 | #rrggbb |  | With `[base]`: stockings painted into the body skin, repainted to this; skin is left alone. |
| `shade_color` | #2a2a30 | #rrggbb |  | With `[base]`: the stockings in shade; where it is written, `outfit.legwear.shade_in` says. |
| `shade_in` | texture | texture, material |  | With `[base]`: `texture` writes the stockings' shade into a shade texture of the body skin's own (MToon reads it); `material` moves the stocking triangles into a material of their own, `<skin>_Legwear_CLOTH`, whose `_ShadeColor` makes their main texture the shade colour, for a shader that reads only the main texture. |
| `top` | 1 | 0.2..1.1 | 0..1.4 | With `[base]`: the highest a stocking texel is looked for, over the height of the hip joints above the floor. |
| `bottom` | 0 | 0..0.8 | 0..1.2 | With `[base]`: the lowest, in the same measure. |

## [shading]

| key | default | safe | limits | meaning |
|---|---|---|---|---|
| `toony` | 0.94 | 0.8..1 | 0..1 | MToon shadingToonyFactor: soft to hard shadow edge. |
| `shift` | 0.1 | -0.2..0.3 | -0.6..0.6 | MToon shadingShiftFactor: more or less of the surface lit. |
| `outline_mm` | 2 | 1..2.6 | 0..3 | Outline width in millimetres. |
| `nose_shadow` | 0 | 0..1 | 0..1 | Painted shadow down one side of the nose; strong in male and dramatic faces. |
| `brow_shadow` | 0.35 | 0..1 | 0..1 | Painted shadow under the inner brows. |
| `face_smoothing` | 1 | 0.8..1 | 0..1 | How far face normals are replaced by a smooth proxy. 0 shades the raw mesh. |

## [sliders]

Named as VRoid Studio's (the Hair group is this tool's own), each -1..1 with 0 leaving the character as written. Either name of a pair may be used; the second counts the other way. 69 of 85 work on a generated character. "base" marks those that also move a `[base]` avatar (geometry only).

| slider (+1) | other way (-1) | group | meaning | 뜻 | base |
|---|---|---|---|---|---|
| `headScaleMag` | `headScaleShrink` | Head | Head larger / smaller | 머리 크게 / 작게 | yes |
| `headWide` | `headNarrow` | Head | Head wider / narrower | 머리 넓게 / 좁게 | yes |
| `eyeIrisScaleXMag` | `eyeIrisScaleXShrink` | IrisShape | Iris wider / narrower | 눈동자 가로 크게 / 작게 |  |
| `eyeIrisScaleYMag` | `eyeIrisScaleYShrink` | IrisShape | Iris taller / shorter | 눈동자 세로 크게 / 작게 |  |
| `gazeUpward` | `gazeDownward` | IrisShape | Look up / down | 시선 위 / 아래 |  |
| `gazeInside` | `gazeOutside` | IrisShape | Look toward the nose / away | 시선 안쪽 / 바깥쪽 |  |
| `eyePosUp` | `eyePosDown` | EyePosition | Eyes higher / lower | 눈 위 / 아래 |  |
| `eyePosOut` | `eyePosIn` | EyePosition | Eyes apart / together | 눈 벌리기 / 모으기 |  |
| `eyeSizeX` | `eyeSizeXShrink` | EyePosition | Eyes wider / narrower | 눈 가로 크게 / 작게 |  |
| `eyeSizeY` | `eyeSizeYShrink` | EyePosition | Eyes taller / shorter | 눈 세로 크게 / 작게 |  |
| `eyeRotateOuter` | `eyeRotateInner` | EyePosition | Outer corner turned up / down | 눈 바깥쪽 회전 / 안쪽 회전 |  |
| `eyeOutsideUp` | `eyeOutsideDown` | EyeShape | Outer part of the eye up / down | 눈꼬리 쪽 올리기 / 내리기 |  |
| `eyeCenterUp` | `eyeCenterDown` | EyeShape | Middle of the upper lid up / down | 눈 가운데 올리기 / 내리기 |  |
| `eyeInsideUp` | `eyeInsideDown` | EyeShape | Inner part of the eye up / down | 눈 앞머리 올리기 / 내리기 |  |
| `eyeShapeFemale` | `eyeShapeMale` | EyeShape | Rounder, softer eyes / flatter, narrower eyes | 여성형 눈 / 남성형 눈 |  |
| `eyelidStraightUpper` |  | EyeShape | Straighter upper lid | 윗눈꺼풀 직선 |  |
| `eyelidStraightLower` |  | EyeShape | Straighter lower lid | 아랫눈꺼풀 직선 |  |
| `eyeJitome` |  | EyeShape | Half-lidded flat stare | 반눈 (지토메) |  |
| `eyeInsideSuppressCurve` |  | EyeShape | Less curve at the inner corner | 눈 앞머리 곡선 억제 |  |
| `eyeDrooping` |  | EyeShape | Drooping eyes | 처진 눈 |  |
| `eyebrowUp` | `eyebrowDown` | EyebrowPosition | Brows higher / lower | 눈썹 위 / 아래 |  |
| `eyebrowSeparate` | `eyebrowGather` | EyebrowPosition | Brows apart / together | 눈썹 벌리기 / 모으기 |  |
| `eyebrowRise` | `eyebrowDrooping` | EyebrowPosition | Outer ends up / down | 눈썹 치켜올리기 / 처지게 |  |
| `eyebrowShapeFemale` | `eyebrowShapeMale` | EyebrowPosition | Thin arched brows / thick straight brows | 여성형 눈썹 / 남성형 눈썹 |  |
| `eyebrowForward` | `eyebrowBackward` | EyebrowPosition | Brow ridge forward / back | 눈썹 앞 / 뒤 | yes |
| `eyebrowRotateOuter` | `eyebrowRotateInner` | EyebrowPosition | Brows turned outer-up / inner-up | 눈썹 바깥 회전 / 안쪽 회전 |  |
| `eyebrowSizeY` | `eyebrowSizeYShrink` | EyebrowPosition | Brows thicker / thinner | 눈썹 두껍게 / 얇게 |  |
| `eyebrowSizeX` | `eyebrowSizeXShrink` | EyebrowPosition | Brows longer / shorter | 눈썹 길게 / 짧게 |  |
| `noseUp` | `noseDown` | Nose | Nose tip up / down | 코끝 위 / 아래 | yes |
| `noseWide` |  | Nose | Broader nose | 넓은 코 | yes |
| `noseBig` | `noseSmall` | Nose | Nose bigger / smaller | 코 크게 / 작게 | yes |
| `noseShapeFemale` | `noseShapeMale` | Nose | Small soft nose / strong straight nose | 여성형 코 / 남성형 코 | yes |
| `noseRootLow` |  | Nose | Lower root of the nose | 콧대 시작점 낮게 | yes |
| `noseCurve` |  | Nose | Arched bridge | 콧대 곡선 | yes |
| `noseBridgeWide` | `noseBridgeNarrow` | Nose | Bridge wider / narrower | 콧대 넓게 / 좁게 | yes |
| `noseWingWide` | `noseWingNarrow` | Nose | Nostrils wider / narrower | 콧볼 넓게 / 좁게 | yes |
| `noseBottomUp` | `noseBottomDown` | Nose | Underside of the nose up / down | 코 밑 위 / 아래 | yes |
| `noseBottomForward` | `noseBottomBackward` | Nose | Underside of the nose forward / back | 코 밑 앞 / 뒤 | yes |
| `noseWholeUp` | `noseWholeDown` | Nose | Whole nose up / down | 코 전체 위 / 아래 | yes |
| `mouthUp` | `mouthDown` | MouthShape | Mouth higher / lower | 입 위 / 아래 |  |
| `mouthWide` | `mouthNarrow` | MouthShape | Mouth wider / narrower | 입 넓게 / 좁게 |  |
| `mouthCornerUp` | `mouthCornerDown` | MouthShape | Corners up / down | 입꼬리 올리기 / 내리기 |  |
| `mouthShapeFemale` | `mouthShapeMale` | MouthShape | Small full mouth / wide plain mouth | 여성형 입 / 남성형 입 | yes |
| `mouthForward` | `mouthBackward` | MouthShape | Mouth forward / back | 입 앞 / 뒤 | yes |
| `earScaleMag` | `earScaleShrink` | Ear | Ears larger / smaller | 귀 크게 / 작게 |  |
| `earTipUp` | `earTipDown` | Ear | Ear tips up / down | 귀 끝 위 / 아래 |  |
| `earTipWide` |  | Ear | Wider top of the ear | 귀 윗부분 넓게 |  |
| `earStandUp` | `earLieDown` | Ear | Ears standing out / lying flat | 귀 세우기 / 눕히기 |  |
| `earRound` |  | Ear | Rounder ears | 둥근 귀 |  |
| `facelineUp` | `facelineDown` | FaceShape | Jaw line higher / lower | 얼굴선 위 / 아래 | yes |
| `mandibleSize` |  | FaceShape | Bigger jaw corners | 턱뼈 크기 | yes |
| `facelineForward` | `facelineBackward` | FaceShape | Jaw line forward / back | 얼굴선 앞 / 뒤 | yes |
| `chinSlim` |  | FaceShape | Slimmer chin | 턱 갸름하게 | yes |
| `chinUp` | `chinDown` | FaceShape | Chin up (short) / down (long) | 턱 위 / 아래 | yes |
| `chinRoundness` |  | FaceShape | Rounder, broader chin tip | 턱 둥글기 | yes |
| `chinSharp` | `chinRound` | FaceShape | Pointed / round chin | 뾰족한 턱 / 둥근 턱 | yes |
| `chinFullCheeked` |  | FaceShape | Fuller cheeks | 볼살 | yes |
| `chinJawForward` | `chinJawBackward` | FaceShape | Chin forward / back | 턱 앞 / 뒤 | yes |
| `chinOutlineFemale` | `chinOutlineMale` | FaceShape | Soft V jaw outline / angular jaw outline | 여성형 턱선 / 남성형 턱선 | yes |
| `sinciputUp` | `sinciputDown` | FaceShape | Top front of the head higher / lower | 정수리 앞쪽 위 / 아래 | yes |
| `faceFemale` | `faceMale` | FaceShape | Softer face / stronger face | 여성적 얼굴 / 남성적 얼굴 | yes |
| `headShapeFemale` | `headShapeMale` | FaceShape | Round forehead, narrow skull / flat forehead, broad skull | 여성형 두상 / 남성형 두상 | yes |
| `neckLong` | `neckShort` | Body | Longer / shorter neck | 목 길게 / 짧게 |  |
| `shoulderBroad` | `shoulderNarrow` | Body | Broader / narrower shoulders | 어깨 넓게 / 좁게 |  |
| `wholeBodyScaleMag` | `wholeBodyScaleShrink` | Body | Whole model larger / smaller (real size) | 전신 크게 / 작게 |  |
| `armLong` | `armShort` | Body | Longer / shorter arms (**not implemented**: the generated model has no arms) | 팔 길게 / 짧게 |  |
| `legLong` | `legShort` | Body | Longer / shorter legs (**not implemented**: the generated model has no legs) | 다리 길게 / 짧게 |  |
| `waistLong` | `waistShort` | Body | Longer / shorter waist (**not implemented**: the generated model ends at the shoulders) | 허리 길게 / 짧게 |  |
| `waistScaleMag` | `waistScaleShrink` | Body | Thicker / thinner waist (**not implemented**: the generated model ends at the shoulders) | 허리 굵게 / 얇게 |  |
| `handScaleMag` | `handScaleShrink` | Body | Larger / smaller hands (**not implemented**: the generated model has no hands) | 손 크게 / 작게 |  |
| `fingerThick` | `fingerThin` | Body | Thicker / thinner fingers (**not implemented**: the generated model has no hands) | 손가락 굵게 / 얇게 |  |
| `footScaleMag` | `footScaleShrink` | Body | Larger / smaller feet (**not implemented**: the generated model has no feet) | 발 크게 / 작게 |  |
| `bustUp` | `bustDown` | Body | Bust higher / lower (**not implemented**: the generated model has no torso below the shoulders) | 가슴 위 / 아래 |  |
| `bustOpen` | `bustClose` | Body | Bust apart / together (**not implemented**: the generated model has no torso below the shoulders) | 가슴 벌리기 / 모으기 |  |
| `bustScaleMag` | `bustScaleShrink` | Body | Bust larger / smaller (**not implemented**: the generated model has no torso below the shoulders) | 가슴 크게 / 작게 |  |
| `figureHeightNeutral` |  | Body | Height, neutral build (**not implemented**: no full body to proportion) | 키 (중성) |  |
| `figureHeightFemale` |  | Body | Height, female build (**not implemented**: no full body to proportion) | 키 (여성) |  |
| `figureHeightMale` |  | Body | Height, male build (**not implemented**: no full body to proportion) | 키 (남성) |  |
| `figureSlenderNeutral` |  | Body | Slenderness, neutral build (**not implemented**: no full body to proportion) | 슬림함 (중성) |  |
| `figureSlenderFemale` |  | Body | Slenderness, female build (**not implemented**: no full body to proportion) | 슬림함 (여성) |  |
| `figureSlenderMale` |  | Body | Slenderness, male build (**not implemented**: no full body to proportion) | 슬림함 (남성) |  |
| `hairFrontVolume` | `hairFrontFlat` | Hair | Fringe standing off the forehead / lying flat | 앞머리 볼륨 | yes |
| `hairSideVolume` | `hairSideFlat` | Hair | Fuller / flatter sides | 옆머리 볼륨 | yes |
| `hairBackVolume` | `hairBackFlat` | Hair | Fuller / flatter back | 뒷머리 볼륨 | yes |
| `hairCrownVolume` | `hairCrownFlat` | Hair | Higher / flatter crown | 정수리 볼륨 | yes |

## [expressions]

Each expression is amounts of the parts below and is exported as a VRM expression (one morph target). `[expressions.happy]` lays its values over the built-in ones; a new name (it needs an underscore) adds an expression. `_l` / `_r` after a sided part means the character's own left / right only.

| part | range | sided | meaning |
|---|---|---|---|
| `brow_y` | -1..1 | yes | whole brow up (+) or down |
| `brow_inner` | -1..1 | yes | inner end up (+, worried) or down (-, angry) |
| `brow_outer` | -1..1 | yes | outer end up (+) or down |
| `brow_arch` | -1..1 | yes | middle bowed up (+) or flattened |
| `brow_pinch` | 0..1 | yes | inner ends drawn together |
| `brow_bold` | 0..1 | yes | brows drawn heavier, so a slant still reads on a small face |
| `eye_close` | 0..1 | yes | upper lid down; 1 is shut |
| `eye_curve` | 0..1 | yes | the shut line arches upward, as smiling eyes do |
| `eye_wide` | 0..1 | yes | upper lid raised |
| `eye_lower` | 0..1 | yes | lower lid raised |
| `eye_slant` | -1..1 | yes | the upper lid lowered toward the nose (+, a glare) or toward the temple (-, sorrow) |
| `eye_gloss` | 0..1 | yes | eyes wet with tears: a larger highlight low in the iris |
| `eye_squeeze` | 0..1 | yes | a shut eye squeezed into a > < shape: the lid line slants down to the nose over a second stroke |
| `iris_size` | -1..1 | yes | iris larger or smaller (shock) |
| `gaze_x` | -1..1 | yes | look toward the character's left (+) or right |
| `gaze_y` | -1..1 | yes | look up (+) or down |
| `mouth_open` | 0..1 |  | how far the mouth opens |
| `mouth_wide` | -1..1 |  | wider (+) or pursed |
| `mouth_round` | 0..1 |  | an O shape instead of a D shape |
| `mouth_corner` | -1..1 |  | corners up (+) or down |
| `mouth_y` | -1..1 |  | mouth up or down |
| `mouth_teeth` | 0..1 |  | upper teeth showing in an open mouth |
| `mouth_grit` | 0..1 |  | teeth clenched and bared across the mouth, as in strain |
| `cheek_puff` | 0..1 | yes | cheeks blown out |
| `cheek_press` | 0..1 | yes | cheek pushed in, bulging round the spot, as by a finger or hand |
| `nose_wrinkle` | 0..1 |  | creases across the bridge of the nose, as in strain |
| `squash` | -1..1 |  | the whole head squashed (+) or stretched (-) |

| built-in expression | parts |
|---|---|
| `happy` | brow_y 0.3, eye_close 1, eye_curve 1, mouth_corner 0.9, mouth_open 0.45, mouth_teeth 0.6, mouth_wide 0.35 |
| `angry` | brow_inner -1, brow_outer 0.6, brow_pinch 0.85, brow_y -0.3, eye_close 0.3, eye_lower 0.45, eye_slant 1, iris_size -0.2, mouth_corner -0.75, mouth_open 0.28, mouth_teeth 1, mouth_wide 0.1 |
| `sad` | brow_bold 1, brow_inner 1, brow_outer -1, brow_pinch 0.7, eye_close 0.3, eye_gloss 1, eye_slant -0.35, gaze_y -0.8, mouth_corner -1, mouth_open 0.08, mouth_wide -0.45 |
| `relaxed` | brow_inner 0.15, brow_y 0.3, eye_close 0.6, eye_slant -0.3, mouth_corner 0.6, mouth_wide 0.1 |
| `surprised` | brow_arch 0.5, brow_y 1, eye_wide 1, iris_size -0.3, mouth_open 0.6, mouth_round 1, mouth_wide -0.3 |
| `aa` | mouth_open 0.8, mouth_teeth 0.4 |
| `ih` | mouth_open 0.24, mouth_teeth 1, mouth_wide 0.5 |
| `ou` | mouth_open 0.3, mouth_round 1, mouth_wide -0.55 |
| `ee` | mouth_open 0.45, mouth_teeth 0.7, mouth_wide 0.28 |
| `oh` | mouth_open 0.65, mouth_round 0.9, mouth_wide -0.2 |
| `blink` | eye_close 1 |
| `blinkLeft` | eye_close_l 1 |
| `blinkRight` | eye_close_r 1 |
| `cheek_puff` | cheek_puff 1, mouth_wide -0.35 |
| `cheek_press_l` | cheek_press_l 1, eye_lower_l 0.5 |
| `cheek_press_r` | cheek_press_r 1, eye_lower_r 0.5 |
| `squash_hit` | brow_inner -1, brow_pinch 0.25, brow_y -0.45, eye_close 1, eye_squeeze 1, mouth_corner -0.6, mouth_grit 1, mouth_wide 0.6, nose_wrinkle 1, squash 0.8 |
| `stretch_hit` | brow_inner 1, brow_outer -0.4, brow_y 0.3, eye_wide 1, iris_size -1, mouth_open 1, mouth_round 0.35, mouth_teeth 0.3, mouth_wide 0.1, squash -0.8 |

## [body]: regions of a full-body avatar

Only a `[base]` avatar has a body; a generated head and shoulders takes none of this. `[body.region.<name>]` takes `volume` (-1..1), `softness` (0..1; 0, the default, adds no spring), `material`, `detail` (0..3 times split) and `stiffness` / `damping` / `travel` to override the material. `[body] material` sets one for the whole figure.

`[body] preset` picks a body type, and `[body.point.<name>]` sets any volume point over it (`front`, `back`, `inner`, `outer` in mm on a 1.6 m figure, `at` along the bone, `arch`; a new name with `on`, `at` and all four adds a point). On an avatar the radii, chest and material apply; the skeleton is not moved.

`[[body.band]]` presses a strap or stocking top into a limb, solved as incompressible flesh under skin: what the band pushes in comes up beside it. It takes `region`, `at` (0..1 along the bone), `width_mm`, and optionally `depth_mm` (5), `open` (`"start"` or `"end"`: which side is bare), `firmness` (stiffness, 0..1; soft material 0.7, firm 0.85), `fabric` (3, how hard the covering holds: stiffer, and pressed in beside the band), `uneven` (0.2) and `exaggerate` (1: the physics as it is).

| preset | height | heads |
|---|---|---|
| `standard` | 1.62 | 6.9 |
| `slender` | 1.57 | 7.2 |
| `glamorous` | 1.66 | 7 |
| `athletic` | 1.69 | 6.9 |
| `soft` | 1.6 | 6.6 |
| `muscular_male` | 1.83 | 8 |
| `slim_male` | 1.77 | 7.7 |
| `tall_model` | 1.8 | 7.8 |
| `robot` | 1.72 | 7.6 |

| volume point | on | at | front | back | inner | outer |
|---|---|---|---|---|---|---|
| `buttock_crease` | pelvis | -1.2 | 40 | 50 | 92 | 92 |
| `buttock_under` | pelvis | -1 | 78 | 90 | 138 | 138 |
| `buttock_apex` | pelvis | -0.55 | 80 | 100 | 155 | 155 |
| `hip_widest` | pelvis | 0.05 | 79 | 97 | 146 | 146 |
| `waistline` | pelvis | 0.9 | 74 | 70 | 124 | 124 |
| `waist_narrow` | waist | 0.45 | 66 | 60 | 104 | 104 |
| `waist_upper` | waist | 0.85 | 70 | 66 | 108 | 108 |
| `rib_lower` | ribcage | 0.12 | 78 | 74 | 116 | 116 |
| `rib_middle` | ribcage | 0.45 | 84 | 80 | 128 | 128 |
| `rib_upper` | ribcage | 0.78 | 66 | 70 | 138 | 138 |
| `shoulder_line` | ribcage | 0.98 | 46 | 56 | 102 | 102 |
| `neck_base` | neck | 0.3 | 40 | 46 | 46 | 46 |
| `neck_top` | neck | 1 | 38 | 42 | 40 | 40 |
| `shoulder_cap` | upper_arm | 0.03 | 46 | 46 | 40 | 50 |
| `arm_upper` | upper_arm | 0.3 | 40 | 40 | 36 | 43 |
| `arm_middle` | upper_arm | 0.56 | 38 | 37 | 34 | 37 |
| `arm_lower` | upper_arm | 0.84 | 31 | 31 | 30 | 31 |
| `elbow` | forearm | 0 | 29 | 34 | 30 | 29 |
| `forearm_upper` | forearm | 0.2 | 36 | 32 | 33 | 35 |
| `forearm_middle` | forearm | 0.5 | 30 | 27 | 26 | 28 |
| `forearm_lower` | forearm | 0.8 | 23 | 21 | 19 | 20 |
| `wrist` | forearm | 0.99 | 24 | 24 | 16 | 16 |
| `palm` | hand | 0.45 | 36 | 33 | 15 | 16 |
| `fingers` | hand | 1.5 | 24 | 22 | 9 | 10 |
| `thigh_root` | thigh | 0 | 76 | 88 | 60 | 72 |
| `thigh_fullest` | thigh | 0.27 | 82 | 85 | 70 | 74 |
| `thigh_middle` | thigh | 0.55 | 70 | 65 | 62 | 70 |
| `above_knee` | thigh | 0.86 | 50 | 45 | 49 | 46 |
| `knee` | calf | 0 | 50 | 41 | 48 | 45 |
| `calf_upper` | calf | 0.16 | 43 | 53 | 47 | 45 |
| `calf_belly` | calf | 0.31 | 39 | 66 | 52 | 50 |
| `above_achilles` | calf | 0.74 | 28 | 31 | 29 | 28 |
| `ankle` | calf | 0.96 | 29 | 22 | 36 | 34 |
| `ankle_base` | calf | 1.09 | 30 | 26 | 28 | 27 |
| `heel` | foot | -0.31 | 22 | 26 | 27 | 27 |
| `foot_arch` | foot | 0.1 | 48 | 25 | 33 | 36 |
| `instep` | foot | 0.5 | 37 | 20 | 37 | 40 |
| `ball` | foot | 1.02 | 17 | 15 | 46 | 45 |
| `big_toe` | foot | 1.34 | 13 | 12 | 42 | 34 |
| `toe_tip` | foot | 1.6 | 9 | 8 | 28 | 14 |

| region | volume | spring |
|---|---|---|
| `thigh` | yes | a new one |
| `calf` | yes | a new one |
| `upper_arm` | yes | a new one |
| `forearm` | yes | a new one |
| `chest` | yes | the avatar's own `Bust` bones, else a new one |
| `belly` | yes | a new one |
| `hips` | yes | a new one |
| `skirt` |  | the avatar's own `Skirt` bones only |
| `sleeve` |  | the avatar's own `Sleeve` bones only |

| material | stiffness | damping | travel | gives under a band |
|---|---|---|---|---|
| `firm` | 0.9 | 0.3 | 0.22 | 1 |
| `rigid` | 0 | 1 | 0 | 0 |
| `soft` | 0.35 | 0.12 | 0.45 | 1 |

## [base]: correcting a finished VRM

`model = "avatar.vrm"` (VRM 0.x from VRoid) switches to correcting that avatar; paths are
relative to the character file. `hair = "other.vrm"` takes the hair of another file with the
same licence terms, and `drop_hair = [0, 1]` leaves out the strands numbered on the sheet and in
the report's `hair_strands`. Only the `base.*` values change the shape then. Colours repaint the
avatar only when written: `hair.color`, `hair.tip_color`, `hair.shade_color`,
`eyes.iris.top_color`, `eyes.iris.bottom_color`, `skin.color`, `brows.color`, `eyes.lash.color`,
`outfit.color`, `outfit.shade_color`, `[outfit.legwear]`; `shading.*` likewise. A shade colour is
written as the MToon `_ShadeColor`, a multiplier: the shade colour over the lit one.

`[base.material."<name>"]` takes `color` and `shade_color` for every material whose name
contains `<name>` (`Tops`, `Bottoms`, `Shoes`, ...). `bake = true` writes `brows.color` and
`eyes.lash.color` into their textures. `mouth_y = 1.38` gives the mouth's height in metres for
a face whose mouth cannot be found on the texture.

## [[hair.strand]]

Extra hand-placed locks (an antenna lock, a long tress). `points` is 2 to 12 entries of
`[x, y, z, width, thickness]` in head heights: x toward the character's left, y up from the chin,
z toward the face. The crown is at y = 1.

```toml
[[hair.strand]]
points = [[0.0, 1.0, 0.05, 0.05, 0.012], [0.02, 1.17, 0.09, 0.03, 0.01], [0.09, 1.19, 0.13, 0.0, 0.0]]
```
