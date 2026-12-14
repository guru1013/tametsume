//! The data file: every value with its range, the presets in `hair.toml`, and the parser.

use std::collections::BTreeMap;
use std::sync::LazyLock;

pub enum Kind {
    Number(f32, f32),
    Whole(i64, i64),
    Choice(&'static [&'static str]),
    Switch,
    Color,
}

pub struct Def {
    /// `section.name`, or a bare name for the top table.
    pub key: &'static str,
    pub kind: Kind,
    pub default: &'static str,
    pub doc: &'static str,
}

const fn d(key: &'static str, kind: Kind, default: &'static str, doc: &'static str) -> Def {
    Def { key, kind, default, doc }
}

use Kind::{Choice, Color, Number, Switch, Whole};

const TIPS: &[&str] = &["pointed", "sharp", "round", "blunt"];

pub const DEFS: &[Def] = &[
    d("color", Color, "#6a4c8c", "Hair in light."),
    d("shade", Color, "#432f5e", "Undersides and the inner layer."),
    d("tie_color", Color, "#c93a55", "Hair ties."),
    d("volume", Number(0.0, 1.0), "0.5", "Sleek to full: how far all hair stands off the head."),
    d("ring", Number(0.0, 1.0), "0.7", "Angel ring: how much of the highlight band round the head shows; 0 none."),
    d("triangle_budget", Whole(2000, 40000), "20000", "Most triangles the hair may have."),
    d("bangs.style", Choice(&["none", "blunt", "parted", "swept"]), "blunt", "Fringe cut."),
    d("bangs.length", Number(0.15, 1.2), "0.47", "Tips, head heights below the crown. 0.46 is the brow, 0.52 the top of the eye."),
    d("bangs.cover", Number(0.1, 1.0), "0.5", "How much of the forehead the fringe covers down to bangs.length: a swept fringe 0.2, a full one 0.9."),
    d("bangs.volume", Number(0.0, 1.0), "0.5", "Thickness of the fringe."),
    d("bangs.over_eyes", Switch, "false", "The head draws its eyes and brows over the fringe (`[eyes] over_hair` in the head file), as anime games do, so the bangs may come down over the eyes: `eyes_covered` then only warns past 60%."),
    d("bangs.clumps", Whole(3, 10), "7", "Tapered locks, each with its own point; 5 to 9 reads as anime."),
    d("bangs.curl", Number(-1.0, 1.0), "0.2", "Tips bent in (+) or flicked out (-)."),
    d("bangs.tip", Choice(TIPS), "pointed", "Shape of each lock's end."),
    d("bangs.part", Number(-1.0, 1.0), "0.0", "Where a parting or sweep sits, -1 the character's right, 1 left."),
    d("sides.length", Number(0.0, 2.6), "1.1", "Locks before the ears, head heights below the crown (1 is the chin). Below 0.2: none."),
    d("sides.volume", Number(0.0, 1.0), "0.5", "Thickness."),
    d("sides.clumps", Whole(1, 5), "2", "Locks a side."),
    d("sides.curl", Number(-1.0, 1.0), "0.3", "Tips bent in (+) or out (-)."),
    d("sides.tip", Choice(TIPS), "pointed", "Shape of each lock's end."),
    d("bangs.stiffness", Number(0.0, 4.0), "3.5", "Spring bones: pull back to the rest shape. Short bangs are stiff."),
    d("bangs.drag", Number(0.0, 1.0), "0.7", "Spring bones: damping."),
    d("bangs.gravity", Number(0.0, 2.0), "0.05", "Spring bones: how hard gravity pulls (VRM gravityPower)."),
    d("sides.gravity", Number(0.0, 2.0), "0.1", "Spring bones: how hard gravity pulls (VRM gravityPower)."),
    d("back.gravity", Number(0.0, 2.0), "0.1", "Spring bones: how hard gravity pulls (VRM gravityPower)."),
    d("tails.gravity", Number(0.0, 2.0), "0.15", "Spring bones: how hard gravity pulls (VRM gravityPower)."),
    d("bangs.swing", Number(5.0, 90.0), "7", "Spring bones: widest angle in degrees a joint may swing from its rest direction. Bangs and sides 20 to 25: they lag but never leave the face."),
    d("sides.swing", Number(5.0, 90.0), "24", "Spring bones: widest angle in degrees a joint may swing from its rest direction."),
    d("back.swing", Number(5.0, 90.0), "38", "Spring bones: widest angle in degrees a joint may swing from its rest direction. Back and tails 45 to 60: hair fans out but never goes level."),
    d("tails.swing", Number(5.0, 90.0), "50", "Spring bones: widest angle in degrees a joint may swing from its rest direction."),
    d("bangs.inertia", Number(0.0, 1.0), "0.1", "Spring bones: how much of the head's own acceleration reaches the chain (UniVRM and three-vrm `center` space). 1 whips, 0 follows the head."),
    d("sides.inertia", Number(0.0, 1.0), "0.3", "Spring bones: share of the head's acceleration that reaches the chain."),
    d("back.inertia", Number(0.0, 1.0), "0.35", "Spring bones: share of the head's acceleration that reaches the chain."),
    d("tails.inertia", Number(0.0, 1.0), "0.4", "Spring bones: share of the head's acceleration that reaches the chain."),
    d("back.strands", Whole(1, 6), "1", "Thin spring chains side by side in each large lock that hangs past the shoulders, so the lock's tip can curl and turn. 1 by default: split, a long back lock's edges flare out into a jagged sheet in a fast head turn. More than 2 stand so close that their ties pull them out of their swing cones."),
    d("sides.strands", Whole(1, 4), "1", "Thin spring chains side by side in each side lock. A side lock is narrow and hangs past the shoulder: split, its halves are parted by the arm and the lock tears into a fan, so one is the default."),
    d("bangs.falloff", Number(0.0, 1.0), "0.0", "Spring bones: how much softer the tip joint is than the root joint (stiffness falls along the chain)."),
    d("sides.falloff", Number(0.0, 1.0), "0.2", "Spring bones: how much softer the tip joint is than the root joint."),
    d("back.falloff", Number(0.0, 1.0), "0.5", "Spring bones: how much softer the tip joint is than the root joint, so the end of a lock curls and the root holds."),
    d("tails.falloff", Number(0.0, 1.0), "0.5", "Spring bones: how much softer the tip joint is than the root joint."),
    d("sides.stiffness", Number(0.0, 4.0), "1.0", "Spring bones: pull back to the rest shape."),
    d("sides.drag", Number(0.0, 1.0), "0.4", "Spring bones: damping."),
    d("back.style", Choice(&["hang", "gathered", "masses"]), "hang", "Falling free, or combed up into the tails' ties, or a few volume masses that each swing as one lump, with pointed tips coming out from under them that flick after."),
    d("back.length", Number(0.5, 3.0), "1.12", "Tips, head heights below the crown (1 is the chin). Unused when gathered."),
    d("back.volume", Number(0.0, 1.0), "0.5", "Thickness and swell."),
    d("back.clumps", Whole(3, 12), "5", "Large locks round the back; the hem has this many points."),
    d("back.curl", Number(-1.0, 1.0), "0.6", "Tips turned under (+) or flipped out (-)."),
    d("back.tip", Choice(TIPS), "pointed", "Shape of each lock's end."),
    d("back.flare", Number(0.0, 1.0), "0.35", "How far the ends spread."),
    d("back.layers", Whole(1, 2), "2", "Layers of locks at the back: 2 lays narrower pointed locks over the seams of the large ones, standing further off the scalp, on hair longer than 0.85, so the back is a mass two locks deep. From 1.6 long the outer layer is two narrow pieces on each large lock, ending above it at uneven heights, with the darker inner hair showing between the locks."),
    d("back.stiffness", Number(0.0, 4.0), "2.2", "Spring bones: pull back to the rest shape."),
    d("back.drag", Number(0.0, 1.0), "0.6", "Spring bones: damping."),
    d("tails.count", Whole(0, 2), "0", "None, one tail, or a pair."),
    d("tails.braid", Switch, "false", "Plait them."),
    d("tails.height", Number(0.0, 1.0), "0.6", "Where they are tied: 0 the nape, 1 the top of the head."),
    d("tails.angle", Number(0.0, 120.0), "0.0", "Degrees round from the back toward the sides. A pair needs 40 or more."),
    d("tails.length", Number(0.3, 3.5), "1.6", "Tie to tip, head heights."),
    d("tails.volume", Number(0.0, 1.0), "0.5", "Thickness of each tail."),
    d("tails.taper", Number(0.0, 1.0), "0.65", "How the tail narrows to its tip: 1 to a point, 0 a full brush that stays wide to the end, as a long anime ponytail is drawn."),
    d("tails.clumps", Whole(3, 9), "5", "Locks a tail is made of."),
    d("tails.curl", Number(-1.0, 1.0), "0.2", "Ends twisted in (+) or flicked out (-)."),
    d("tails.tip", Choice(TIPS), "pointed", "Shape of each lock's end."),
    d("tails.stiffness", Number(0.0, 4.0), "0.6", "Spring bones: pull back to the rest shape."),
    d("tails.drag", Number(0.0, 1.0), "0.35", "Spring bones: damping."),
    d("spikes.count", Whole(0, 48), "0", "Pointed locks standing off the head."),
    d("spikes.length", Number(0.1, 0.8), "0.3", "Head heights."),
    d("spikes.droop", Number(0.0, 1.0), "0.4", "Standing straight out (0) to swept back and down (1)."),
    d("ahoge.length", Number(0.0, 0.6), "0.0", "One stray lock on top, head heights. 0: none."),
    d("ahoge.curl", Number(-1.0, 1.0), "0.5", "Bent forward (+) or back (-)."),
];

pub const PRESETS: &str = include_str!("../../hair.toml");

static TABLE: LazyLock<toml::Table> = LazyLock::new(|| PRESETS.parse().expect("hair.toml"));

pub fn preset_names() -> Vec<&'static str> {
    TABLE.keys().map(String::as_str).collect()
}

#[derive(Clone)]
pub struct Spec {
    values: BTreeMap<&'static str, toml::Value>,
}

impl Spec {
    pub fn num(&self, key: &str) -> f32 {
        let v = &self.values[key];
        v.as_float().or_else(|| v.as_integer().map(|i| i as f64)).expect(key) as f32
    }
    pub fn whole(&self, key: &str) -> usize {
        self.values[key].as_integer().expect(key) as usize
    }
    pub fn text(&self, key: &str) -> &str {
        self.values[key].as_str().expect(key)
    }
    pub fn switch(&self, key: &str) -> bool {
        self.values[key].as_bool().expect(key)
    }
    pub fn color(&self, key: &str) -> [u8; 3] {
        color(self.text(key)).expect(key)
    }

    /// Defaults, then the preset, then what the file says.
    pub fn parse(file: &toml::Table) -> Result<Spec, String> {
        let mut values = BTreeMap::new();
        for def in DEFS {
            let v = match def.kind {
                Number(..) => toml::Value::Float(def.default.parse().expect(def.key)),
                Whole(..) => toml::Value::Integer(def.default.parse().expect(def.key)),
                Switch => toml::Value::Boolean(def.default == "true"),
                Choice(_) | Color => toml::Value::String(def.default.into()),
            };
            values.insert(def.key, v);
        }
        let mut spec = Spec { values };
        if let Some(name) = file.get("preset") {
            let known = || preset_names().join(", ");
            let name = name.as_str().ok_or_else(|| format!("hair.preset is a name: one of {}", known()))?;
            let table = TABLE.get(name).and_then(|t| t.as_table()).ok_or_else(|| format!("no hair preset `{name}`; one of {}", known()))?;
            spec.apply(table)?;
        }
        let mut own = file.clone();
        own.remove("preset");
        spec.apply(&own)?;
        if spec.text("back.style") == "gathered" && spec.whole("tails.count") == 0 {
            return Err("back.style = \"gathered\" combs the hair into ties: set tails.count to 1 or 2".into());
        }
        if spec.whole("tails.count") == 2 && spec.num("tails.angle") < 40.0 {
            return Err("tails.count = 2 needs tails.angle of 40 or more, or the two grow through each other".into());
        }
        Ok(spec)
    }

    fn apply(&mut self, table: &toml::Table) -> Result<(), String> {
        for (name, value) in table {
            if let Some(inner) = value.as_table() {
                let sections: Vec<&str> = {
                    let mut all: Vec<&str> = DEFS.iter().filter_map(|d| d.key.split_once('.').map(|k| k.0)).collect();
                    all.dedup();
                    all
                };
                if !sections.contains(&name.as_str()) {
                    return Err(format!("unknown table `hair.{name}`; one of {}", sections.join(", ")));
                }
                for (key, value) in inner {
                    self.set(&format!("{name}.{key}"), value)?;
                }
            } else {
                self.set(name, value)?;
            }
        }
        Ok(())
    }

    fn set(&mut self, key: &str, value: &toml::Value) -> Result<(), String> {
        let Some(def) = DEFS.iter().find(|d| d.key == key) else {
            let section = key.split_once('.').map(|k| k.0);
            let known: Vec<&str> = DEFS.iter().map(|d| d.key).filter(|k| k.split_once('.').map(|k| k.0) == section).collect();
            return Err(format!("unknown key `hair.{key}`; allowed here: {}", known.join(", ")));
        };
        let stored = match def.kind {
            Number(low, high) => value
                .as_float()
                .or_else(|| value.as_integer().map(|i| i as f64))
                .filter(|v| (low as f64 - 1e-6..=high as f64 + 1e-6).contains(v))
                .map(toml::Value::Float)
                .ok_or_else(|| format!("hair.{key} is a number from {low} to {high}, not {value} ({})", def.doc))?,
            Whole(low, high) => value
                .as_integer()
                .filter(|v| (low..=high).contains(v))
                .map(toml::Value::Integer)
                .ok_or_else(|| format!("hair.{key} is a whole number from {low} to {high}, not {value} ({})", def.doc))?,
            Choice(options) => value
                .as_str()
                .filter(|v| options.contains(v))
                .map(|v| toml::Value::String(v.into()))
                .ok_or_else(|| format!("hair.{key} is one of {}, not {value} ({})", options.join(", "), def.doc))?,
            Switch => value.as_bool().map(toml::Value::Boolean).ok_or_else(|| format!("hair.{key} is true or false"))?,
            Color => value
                .as_str()
                .filter(|v| color(v).is_some())
                .map(|v| toml::Value::String(v.into()))
                .ok_or_else(|| format!("hair.{key} is a colour like \"#6a4c8c\", not {value}"))?,
        };
        self.values.insert(def.key, stored);
        Ok(())
    }
}

fn color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}
