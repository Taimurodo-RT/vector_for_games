//! The contract of a scene: what a game can bind to without reading the drawing. Its boards and
//! their sizes, animations, state machines with their states and inputs, pose parameters,
//! events, sides, pointer listeners, attachment points and areas. `motif contract` writes it as
//! JSON, and a game (Forge) checks its bindings against it when the `.msc` changes. Inputs, states, animations, events
//! and parameters carry their hidden ids (`id=…`), so a binding survives a rename.

use motif_core::{Document, EventValue, IdKind, InputKind};
use serde::{Deserialize, Serialize};

/// The version of the contract's own layout: it grows when a field changes its meaning.
pub const CONTRACT_VERSION: u32 = 4;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    pub contract: u32,
    pub boards: Vec<Board>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub name: String,
    pub width: f64,
    pub height: f64,
    pub animations: Vec<Animation>,
    pub machines: Vec<Machine>,
    pub parameters: Vec<Parameter>,
    /// Every event the board's animations send, by name, sorted, each once.
    pub events: Vec<EventName>,
    /// Attachment points (`socket`): objects whose place, turn and scale the game reads.
    pub sockets: Vec<String>,
    /// Areas (`area`): shapes whose outline the game reads and that are never drawn.
    pub areas: Vec<String>,
    /// `directions`: the sides the game can face, from facing the viewer round clockwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sides: Option<Sides>,
    /// Live boolean operations (`group … combine subtract`), so that a game knows what the
    /// scene costs. The field is left out of a scene without them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub combines: Vec<Combine>,
    /// The themes the board can be shown in (`theme dark { … }`), by name: a game picks one,
    /// or none for the scene as it is written. The field is left out of a scene without them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub themes: Vec<String>,
    /// Some repeats of the board differ by a seed (`repeat … vary-rot 15`): a game may give its
    /// own seed for another variant of the drawing. The field is left out of a scene without them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub varies: bool,
    /// The other files the board is read with (`include "kit.msc"`), as paths from the folder of
    /// the scene: the scene does not open without them, and changes when one of them changes.
    /// The field is left out of a scene that includes nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub includes: Vec<String>,
    /// The board is a tile that repeats (`artboard … tile`): `"xy"`, `"x"` or `"y"`, the sides
    /// its picture goes on across. Laid side by side along them it shows no seam. The field is
    /// left out of a board that is not a tile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<String>,
    /// The words the game finds the board by (`tags трава земля` under its `artboard` line), as
    /// written. The field is left out of a board without them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Combine {
    /// The group that holds the operation.
    pub group: String,
    /// `union`, `subtract`, `intersect` or `exclude`.
    pub op: String,
    /// The shapes it is made of, bottom first: the first one draws the result.
    pub shapes: Vec<String>,
    /// A shape whose outline or place in the group changes while the scene plays: the outline
    /// of the operation is computed anew on every frame it moves. Without one it is computed once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    /// The hidden id (`id=…`) the game binds to: it stays when the name changes. Missing until
    /// Motif saves the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    /// Seconds.
    pub duration: f64,
    #[serde(rename = "loop")]
    pub looping: bool,
    /// In time order.
    pub events: Vec<Event>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    /// The hidden id (`id=…`) the game binds to: it stays when the name changes. Missing until
    /// Motif saves the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    /// Seconds into the animation.
    pub time: f64,
    /// What the game is told with the event (`damage=2`): numbers, true/false and text.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub data: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventName {
    /// The hidden id (`id=…`) the game binds to: it stays when the name changes. Missing until
    /// Motif saves the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Machine {
    pub name: String,
    pub inputs: Vec<Input>,
    /// The first is where the machine starts.
    pub states: Vec<State>,
    /// Objects whose pointer hover, press, click or position drive an input (`listen`).
    pub pointer: Vec<Listener>,
    /// `machine Arms layer Hero`: the machine plays on top of this one at the same time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// The hidden id (`id=…`) the game binds to: it stays when the name changes. Missing until
    /// Motif saves the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    /// `number`, `bool` or `trigger`.
    pub kind: String,
    pub default: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    /// The hidden id (`id=…`) the game binds to: it stays when the name changes. Missing until
    /// Motif saves the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub animation: String,
    /// A blend state: the animations it mixes by a number input. `animation` is then the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<StateBlend>,
}

/// `state Move blend speed Walk 0 Run 1`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateBlend {
    pub input: String,
    /// Sorted by `at`.
    pub points: Vec<BlendPoint>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlendPoint {
    pub animation: String,
    pub at: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listener {
    pub node: String,
    /// `hover`, `press`, `click`, `x` or `y`.
    pub event: String,
    pub input: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    /// The hidden id (`id=…`) the game binds to: it stays when the name changes. Missing until
    /// Motif saves the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The name the script and the animation tracks use (`turn`).
    pub name: String,
    /// The name shown in Motif (`Поворот головы`).
    pub title: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sides {
    pub names: Vec<String>,
    /// The left-facing sides are the right-facing ones flipped by the game.
    pub mirror: bool,
}

/// The contract of every board of a scene, in the order they are written.
pub fn contract<'a>(boards: impl IntoIterator<Item = &'a Document>) -> Contract {
    Contract { contract: CONTRACT_VERSION, boards: boards.into_iter().map(board).collect() }
}

/// [`contract`] as JSON, two-space indented with a final newline, the way sample contracts are
/// stored.
pub fn contract_json<'a>(boards: impl IntoIterator<Item = &'a Document>) -> String {
    let mut s = serde_json::to_string_pretty(&contract(boards)).expect("a contract is plain data");
    s.push('\n');
    s
}

fn board(doc: &Document) -> Board {
    let id = |kind, owner: &str, name: &str| doc.ids.get(kind, owner, name).map(str::to_string);
    let mut names: Vec<&str> = doc.animations.iter().flat_map(|a| a.events.iter().map(|e| e.name.as_str())).collect();
    names.sort();
    names.dedup();
    let events = names.into_iter().map(|name| EventName { id: id(IdKind::Event, "", name), name: name.to_string() }).collect();
    Board {
        name: doc.artboard.name.clone(),
        width: doc.artboard.width,
        height: doc.artboard.height,
        animations: doc
            .animations
            .iter()
            .map(|a| {
                let mut events: Vec<Event> =
                    a.events.iter().map(|e| Event { id: id(IdKind::Event, "", &e.name), name: e.name.clone(), time: e.time, data: data(&e.data) }).collect();
                events.sort_by(|a, b| a.time.total_cmp(&b.time));
                Animation { id: id(IdKind::Animation, "", &a.name), name: a.name.clone(), duration: a.duration, looping: a.looping, events }
            })
            .collect(),
        machines: doc
            .machines
            .iter()
            .map(|m| Machine {
                name: m.name.clone(),
                inputs: m
                    .inputs
                    .iter()
                    .map(|i| Input { id: id(IdKind::Input, &m.name, &i.name), name: i.name.clone(), kind: kind(i.kind).into(), default: i.default })
                    .collect(),
                states: m
                    .states
                    .iter()
                    .map(|s| State {
                        id: id(IdKind::State, &m.name, &s.name),
                        name: s.name.clone(),
                        animation: s.anim.clone(),
                        blend: s.blend.as_ref().map(|b| StateBlend {
                            input: b.input.clone(),
                            points: b.points.iter().map(|(a, at)| BlendPoint { animation: a.clone(), at: *at }).collect(),
                        }),
                    })
                    .collect(),
                pointer: m.listeners.iter().map(|l| Listener { node: l.node.clone(), event: l.event.keyword().into(), input: l.input.clone() }).collect(),
                layer: m.layer.clone(),
            })
            .collect(),
        parameters: doc
            .parameters
            .iter()
            .map(|p| Parameter { id: id(IdKind::Parameter, "", &p.id), name: p.id.clone(), title: p.name.clone(), min: p.min, max: p.max, default: p.default })
            .collect(),
        events,
        sockets: doc.nodes.iter().filter(|n| n.socket).map(|n| n.id.clone()).collect(),
        areas: doc.nodes.iter().filter(|n| n.area).map(|n| n.id.clone()).collect(),
        sides: doc.directions.as_ref().map(|d| Sides { names: d.names().iter().map(|s| s.to_string()).collect(), mirror: d.mirror }),
        combines: doc
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                Some(Combine {
                    group: n.id.clone(),
                    op: n.combine?.keyword().into(),
                    shapes: combine_shapes(doc, i),
                    moved_by: doc.combine_moved_by(i).map(str::to_string),
                })
            })
            .collect(),
        themes: doc.themes.clone(),
        varies: doc.varies,
        includes: doc.includes.clone(),
        tile: match (doc.tile.x, doc.tile.y) {
            (true, true) => Some("xy".into()),
            (true, false) => Some("x".into()),
            (false, true) => Some("y".into()),
            (false, false) => None,
        },
        tags: doc.tags.clone(),
    }
}

/// The shapes of the operation of group `g` as written: every shape in it, whether an inner
/// operation takes it in first or not.
fn combine_shapes(doc: &Document, g: usize) -> Vec<String> {
    doc.combine_members(g).into_iter().map(|i| doc.nodes[i].id.clone()).collect()
}

fn data(pairs: &[(String, EventValue)]) -> serde_json::Map<String, serde_json::Value> {
    pairs
        .iter()
        .map(|(k, v)| {
            let v = match v {
                EventValue::Number(n) => serde_json::json!(n),
                EventValue::Bool(b) => serde_json::json!(b),
                EventValue::Text(t) => serde_json::json!(t),
            };
            (k.clone(), v)
        })
        .collect()
}

fn kind(k: InputKind) -> &'static str {
    match k {
        InputKind::Number => "number",
        InputKind::Bool => "bool",
        InputKind::Trigger => "trigger",
    }
}
