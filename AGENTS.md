# Making motion assets with Tametsume

This is the working guide for a coding agent asked to make a motion. The loop is: write a TOML
file, compile it, read the JSON report, look at the sheet, edit, repeat. One round takes
about a second.

```
cargo run --release -- my_move.toml --skeleton character.skel.json
```

`out/<name>.sheet.png` shows every key and the moments between, from three sides, with the hit
marked. Open it and look; the numbers do not tell you whether a pose reads well.

## Before writing anything

Collect these from the target game. Guessing them is the main source of rework.

1. **Skeleton**: `python tools/extract_skeleton.py model.vrm character.skel.json`.
2. **Weapon**: grip-to-tip `length`, grip-to-butt `handle`, and how it is mounted (`tilt`).
3. **The idle pose** the game returns to. Make it the first and last key, or the clip will pop.
4. **Timing** the game expects: when the blow lands and when the next input is accepted. Put the
   hit key on the former and `cancel` on the latter.

## Writing an attack

Order of keys: idle → wind-up (`out`) → hold → impact (`in`, `hit = true`) → follow-through
(`snap`, `follow`) → zanshin → idle (`out`). Name the hold with the same pose as the wind-up so
it keeps creeping (`drift`).

- Compared with idle, acting poses sit lower, step wider and lean more. Otherwise the move
  reads weightless however fast it is (the `stiff_hit` hint).
- Twist the chest against the hips in the wind-up and let it pass through in the follow-through.
- Heavier blows hold longer: `stop` about 0.05 light, 0.1 heavy, 0.2 finisher. Do not bake
  hit-stop into the poses if the game freezes at run time.
- A guard reaches its pose in under 0.08 s (`snap`) and then barely moves.
- Combos: the next attack uses `after`; its wind-up should start where the last one ended.
- Spins use `spin`, counting past 360. Lift the feet while turning.
- Give the free hand a shape that says something (`left_fingers`: `claw` gathering power,
  `spread` releasing it, `seal` along a blade, `fist` tucked back). A relaxed hand in a big
  pose looks unfinished. Check the close-up row at the bottom of the sheet.
- A long weapon has two ends: the butt points opposite the head. Check where it goes.

## Reading the report

| code | what to change |
|---|---|
| `blade_hits_body` | move the hand away from the body part named, or tilt `blade` away |
| `out_of_reach` | add the printed vector to that hand or foot, or move the hips |
| `wrist_bent` | turn `blade` more across the forearm, or move the elbow |
| `foot_slide` | keep planted feet at the same position, or lift them while they move |
| `weak_impact` | ease into the hit with `in`; a fast wind-up should not outrun the strike |
| `stiff_hit` | drop the hips, widen the stance or step |
| `seam_gap` | the first pose does not match the previous attack's cancel pose |

## Finishing

Measurements and a mannequin are not the final check. Play the clip on the real character,
next to the motion it replaces, at the same moments, and say honestly which ones are better.
