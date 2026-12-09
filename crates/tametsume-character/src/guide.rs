//! The working guide given to an agent, followed by the parameter document.

const WORK: &str = r##"# Making an anime-style head with tametsume-character

Write a `character.toml`, build it, read the report, look at the sheet, edit, repeat.
One round takes a few seconds.

```
tametsume-character hero.toml [--out dir]
```

Over MCP call `build` with `toml` (the text) or `path`; pass `views` to see chosen angles large.

Nothing is collected unless you pass `--log <dir>` (MCP: `log`), which keeps the parameters, metrics,
renders and a copy of the art there as training data; ask the user first.

It writes `<name>.vrm` (head, neck, collar and hair with the VRM 1.0 toon material, and the
expressions; not a full
avatar: no body, and the humanoid bones VRM requires carry nothing but head and shoulders),
`<name>.sheet.png` and `<name>.report.json`.

## Writing a character

A file needs `name` and only what differs from the defaults. Start small:

```toml
name = "hero"
[eyes]
tilt_deg = 10.0
[hair]
color = "#2c2833"
shade_color = "#17141f"
[hair.front]
preset = "swept"
part = -0.5
```

- Give `hair.color` together with `hair.shade_color` and `hair.highlight_color`; a shadow
  colour left at its default will not match.
- What tells characters apart, most to least: hair shape and colour, eye aspect and tilt,
  iris colour, brow angle, face outline. Nose and mouth matter least in this style.
- Long narrow eyes (`aspect` 0.4..0.55), a wider jaw, thick low brows, thin lashes and a thicker
  neck read as male; set `style.reference = "male"` so the report compares with male drawings.
- Look at the 45 degree and side cells of the sheet as hard as the front.

## Sliders

`[sliders]` takes the sliders of VRoid Studio by name, each -1..1, on top of the parameters.
They have the same names and meaning but their own shapes here, so a value copied from VRoid
Studio is only a starting point. They are listed at the end of this guide.

```toml
[sliders]
eyeOuterCanthusUp = 0.4
noseDown = 0.3        # the same slider as noseUp = -0.3
earSizeMag = -0.2
```

Shape the character with the parameters first (they carry the checks and reference ranges),
then use sliders for what the parameters cannot say. Several pushed to 1 at once can break
the face; look at the sheet.

## Expressions

A generated head has the VRM presets happy angry sad relaxed surprised aa ih ou ee oh blink
blinkLeft blinkRight, and the soft-face shapes cheek_puff cheek_press_l cheek_press_r
squash_hit stretch_hit. Retune any of them, or add your own, with amounts of the parts listed
at the end of this guide:

```toml
[expressions.happy]
mouth_open = 0.2          # laid over the built-in values
[expressions.smug_grin]   # new names need an underscore
brow_inner_l = 0.8
mouth_corner = 0.7
eye_close = 0.35
```

`tametsume-character shot hero.toml face.png --expression smug_grin` shows one.

## Body (full-body `[base]` avatars only)

```toml
[body.region.thigh]
volume = 0.4        # fuller; the mesh keeps its UVs and weights
softness = 0.5      # a spring bone; left out, nothing swings
[[body.band]]       # a stocking top pressing in
region = "thigh"
at = 0.35
width_mm = 30
depth_mm = 5
firmness = 0.7      # stiffness of the flesh; left out, the material decides
```

A band is solved as incompressible flesh under skin: what it pushes in comes up beside it,
further and lower the firmer the flesh. `exaggerate` (1) scales that swell; leave it at 1
unless the result does not read at the size the game shows it.

`[body] preset = "glamorous"` picks a body type (`params` lists them and the volume points);
`[body.point.thigh_fullest] front = 90` sets a point over it. `tametsume-character mannequins
--out dir` draws every body type and the points, from code alone.

`material = "rigid"` (on `[body]` or a region) is for robots and armour: no springs, and the
avatar's own are removed. The report's `body` gives cracks, normal jumps, texture stretch and
what bending each joint does; `<name>.body.json` lists the volumes and masses.
`test_clip = "x.clip.json"` under `[body]` bends the joints as that motion does, and
`tametsume-character body <character.toml> --out dir` draws the layers, one upper arm on a
checker and in two tones, and volume comparisons.

## Colours of a `[base]` avatar

```toml
[base]
model = "avatar.vrm"
bake = true                   # brow and lash colours into their textures, not only the factor
[base.material."Tops"]        # every material whose name contains "Tops"
color = "#f6f6f8"             # the texture's main colour; trims of other colours stay
shade_color = "#c8cad4"       # that colour in shade
[base.material."Shoes"]
color = "#151515"
[outfit.legwear]              # stockings painted into the body skin
color = "#6e6e76"
shade_color = "#505056"
```

- A `shade_color` is the colour the texture's median takes in shade. MToon multiplies, so what
  is written as `_ShadeColor` is a multiplier: shade over lit, per channel in linear light. The
  report's `colours` prints it (`shade_multiplier`, `_ShadeColor`) beside the median lit and
  shade colours in sRGB, so a game with its own shader can compare numbers, not pictures.
- Choose a shade of the lit colour's own hue, darker (warmer for skin and brown hair). A
  multiplier whose hue is off by more than about 15 degrees warns `shade_hue_shift`: a brown
  with a shade bluer than its green turns mauve wherever it is in shadow.
- Default VRoid clothes have a lavender `_ShadeColor`; a white top then reads lavender in a game
  that shades most of it. Give the top a neutral or warm grey `shade_color`.
- `[outfit.legwear]` repaints only texels on the legs clearly darker than the skin (`top` and
  `bottom` bound the band, as fractions of the hip height); skin and anything outside the band
  stay. Their shade goes into a shade texture of the body skin's own, so the skin's rose shade
  does not turn them brown; a shader that reads only the main texture gets
  `shade_if_only_the_main_texture_is_read`. For such a shader set `shade_in = "material"`: the
  stocking triangles move into a cloth material of their own (`..._Legwear_CLOTH`) whose
  `_ShadeColor` gives the shade from the main texture.
- A material given a `shade_color` is shaded from its main texture from then on (VRoid's own
  shade textures are bluer), so MToon and a main-texture-only shader agree.
- `hair.tip_color` grades each lock from its root to its tip.
- `--flat` writes `<name>.flat.png`: the figure and face with no light at all, all lit and all in
  shade, with swatches of every material changed.
- `drop_hair = [3, 4]` drops the locks numbered on the sheet's lower row (`hair_strands` in the
  report): VRoid's merged hair is split by the bone chain each lock swings on. Numbers do not
  change when others are dropped.
- A face whose mouth is not painted clearly enough to find is placed by its `FaceMouth`
  material, or by `[base] mouth_y` (metres, as the file has it).

## Reading the report

`issues` has `level` (`error`: do not ship; `warning`: usually looks wrong; `hint`: differs
from the measured drawings, possibly on purpose), a `code`, and `change`, a list of
`{param, now, try}`. `proportions` lists every landmark ratio of the model beside the value
read from anime drawings.

| code | meaning |
|---|---|
| `beyond_safe` | a value outside the reviewed range; the result has not been looked at |
| `eyes_crowded` | the outer eye corners reach the edge of the face |
| `feature_order` | brow, eye, nose, mouth and chin overlap or touch |
| `bangs_cover_eyes` | hair hides more than a quarter of an eye from the front |
| `fringe_gap` | a straight fringe lets the forehead show through like a comb |
| `far_eye_lost` | at 45 degrees the far eye is hidden, by hair or by the face itself |
| `shadow_islands` | the face breaks into shadow patches as the light moves |
| `half_face_shadow` | a light from the front half shades a third or more of the face instead of a crescent along the far cheek |
| `straight_terminator` | the shadow edge above the eye runs straight up to the hairline instead of curving round the brow and temple |
| `floating_shadow` | a shadow patch sits out on the cheek with lit skin between it and the outline |
| `faint_at_distance` | eyes, nose or mouth barely stand out of the skin in the game-distance thumbnails |
| `mouth_lost_at_distance` | an open-mouth expression shows as a shut mouth in the smallest game-distance thumbnail |
| `face_proportions` | eye line, nose tip or mouth sit too high up the head, or the philtrum is long, against the VRoid sample avatars: the middle of the face reads realistic |
| `eyes_washed_out` | the iris is too pale to read at a distance |
| `hair_blends_with_skin` | hair and skin are the same lightness |
| `strand_inside_head` | a hand-placed lock goes into the skull |
| `over_budget` | more than 34000 triangles |
| `off_reference` | a landmark ratio is outside the range of the reference drawings |
| `slider_ignored` | a slider is set that does nothing on this model |
| `body_ignored` | `[body]` on a model that has no body |
| `expressions_ignored` | `[expressions]` on a `[base]` avatar, which keeps its own |
| `shade_hue_shift` | a shade multiplier turns the hue of a lit colour by more than about 15 degrees: the shaded part changes colour |
| `bake_shared` | `bake` asked for, but the brow or lash texture is shared with other materials; only the factor was set |
| `mouth_not_painted` | no painted mouth found on a `[base]` face; it was placed by the FaceMouth material or `mouth_y` |

The checks find measurable faults only. No issues does not mean the character looks good or
looks like anyone in particular: open the sheet.

"##;

pub fn text() -> String {
    format!("{WORK}{}{}", crate::matching::document(), crate::registry::document())
}
