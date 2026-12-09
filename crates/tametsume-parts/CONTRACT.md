# Parts harnesses: the contract

One crate, one module per kind (`hair`, `clothing`, `shoes`, `accessory`, `weapon`).

## What every harness must have
1. **Run by CLI and MCP**: already wired; fill in `build` and `GUIDE` in your module.
2. **Designed by data**: a TOML table of named, ranged, documented values, with a few presets.
   Unknown keys and out-of-range values are errors that say what is allowed. No hand-placed
   vertices in the file.
3. **Judged by its own engine**: `Part::issues` with a code, a message that says what to
   change, and numbers in `metrics`. Every check needs a test that feeds it a broken part and
   sees it fire, and a test that every shipped preset passes it. A check that cannot fail is
   not a check. `GUIDE` lists every code.

## Files you own
- `src/<kind>.rs`, and submodules under `src/<kind>/` if it grows (tests go inside them)
- `<kind>.toml` for preset data, `examples/<kind>/*.toml`
Do not edit `lib.rs`, `output.rs`, `mcp.rs`, `main.rs`, other kinds, or other crates. If the
shared code lacks something or is wrong, say so in your report instead of changing it.

## Frame
Metres, +Y up, facing -Z, the character's left toward -X. `Wearer::joint`, `distance`
(negative inside the skin) and `normal`. Weapons are built in the grip's frame placed at the
right hand, blade or barrel along -Z.

## Done means
- `cargo test --release -p tametsume-parts` passes, no new warnings.
- Presets built, every sheet looked at by you; faults you see are fixed or reported.
- Shape quality is judged at close range and at the small game-size picture. Anime reading
  matters more than realism; build the plain result first and exaggerate only where it fails.
- One committed branch, no push, no merge.
- Report: what works, what looks bad, what the checks cannot see, what you did not verify.

## Rules
- All geometry is made by your code. No downloaded or copied model, texture or code from
  another product. No new dependencies or downloads.
- Demonstrations use the mannequin presets (adult proportions) only.
- No names of private projects, people or local paths in tracked files or commit messages.
- Commit messages end with: `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`

## Springs: the tool against the game
The hair simulation steps each frame 8 times (`hair::sim::SUBSTEPS`), but game runtimes step
VRM springs once per frame. On a fast bend the two hang visibly differently. To see the hair as
a game will draw it, set `TAMETSUME_HAIR_STEPS=1`. Before calling a hair defect real or fixed,
look at it both ways.
