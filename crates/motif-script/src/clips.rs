//! Character clips for the ReyVec engine (`motif clips`): every clip of a board baked into what
//! the engine already draws — shapes, and for every frame each shape's place, tint and morph
//! number. The engine solves none of Motif's rig: bones, IK, cages, parameters and physics are
//! already in the numbers. The contract is part 7 of `docs/motif-morph.md` in ReyVec.
//!
//! A part whose outline never changes is one contour moved by its transform. A part that bends
//! keeps the outlines of the frames that differ, and its morph number says which one is shown.
//! What the engine cannot show (effects, dashes, masks) comes back as warnings.

use crate::reyvec::{MorphGradient, compact_numbers, hex, morph_gradient, round, rounded};
use motif_core::kurbo::{Affine, BezPath, PathEl, Point, Stroke, StrokeOpts};
use motif_core::{Cap, Color, Document, EventValue, IdKind, Join, ShapeKind, SimCache};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const REYVEC_CLIPS_FORMAT: &str = "reyvec-clips";
pub const REYVEC_CLIPS_VERSION: u32 = 1;
/// Frames a second when the caller does not ask for another rate.
pub const REYVEC_CLIPS_FPS: f64 = 30.0;
/// Outlines closer than this (in Motif pixels) count as the same frame of a bending part.
const SAME: f64 = 0.25;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipsFile {
    pub format: String,
    pub version: u32,
    pub y: String,
    pub units: String,
    pub board: String,
    pub size: [f64; 2],
    pub fps: f64,
    pub parts: Vec<ClipPart>,
    pub clips: Vec<Clip>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipPart {
    pub id: String,
    pub fill_rule: String,
    /// `#rrggbb`. Plain fills are white here and get their colour from the tint, so a colour
    /// that changes in a clip needs nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpha: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<MorphGradient>,
    /// One contour for a stiff part; the kept frames for a bending one. SVG `d`, y up, in the
    /// part's own units.
    pub contours: Vec<String>,
    /// The part is the outline of a stroke, filled.
    #[serde(default)]
    pub from_stroke: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub duration: f64,
    #[serde(rename = "loop")]
    pub looping: bool,
    /// One for each part, in the order of `parts`.
    pub tracks: Vec<Track>,
    pub events: Vec<ClipEvent>,
    pub sockets: Vec<Placed>,
    pub areas: Vec<Placed>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    /// From the part's units to the board's (y up, 0 0 at the bottom-left corner), a frame each;
    /// one value when it does not change.
    pub transform: Vec<[f64; 6]>,
    /// `#rrggbbaa` multiplier, a frame each or one value; alpha 0 hides the part.
    pub tint: Vec<String>,
    /// Which contour is shown, a frame each or one value; missing for a stiff part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub morph: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipEvent {
    pub name: String,
    pub time: f64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub data: BTreeMap<String, serde_json::Value>,
}

/// A socket or an area: its name, an area's outline, its place on every frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placed {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contours: Vec<String>,
    pub transform: Vec<[f64; 6]>,
}

impl ClipsFile {
    /// As JSON text, each list of plain numbers on one line.
    pub fn to_json(&self) -> String {
        compact_numbers(&serde_json::to_string_pretty(self).expect("a clips file is plain data"))
    }
}

/// What one painted thing of the board is at one frame.
struct Sample {
    path: BezPath,
    place: Affine,
    tint: Color,
}

/// A painted thing of the board: a fill, or the outline of a stroke.
struct Source {
    node: usize,
    stroke: bool,
}

/// Every clip of `doc` baked at `fps` frames a second, and what the engine will show otherwise.
pub fn reyvec_clips(doc: &Document, fps: f64) -> (ClipsFile, Vec<String>) {
    let fps = if fps.is_finite() && fps >= 1.0 { fps.min(120.0) } else { REYVEC_CLIPS_FPS };
    let mut warnings = Vec::new();
    let sources = sources(doc, &mut warnings);
    // Every frame of every clip, posed once: what each part looks like there.
    let mut frames: Vec<Vec<Vec<Option<Sample>>>> = Vec::new();
    for a in &doc.animations {
        let count = (a.duration * fps).round().max(0.0) as usize;
        let mut cache = SimCache::default();
        let mut clip = Vec::with_capacity(count + 1);
        for f in 0..=count {
            let posed = a.pose_with(doc, (f as f64 / fps).min(a.duration), &mut cache);
            clip.push(sources.iter().map(|s| sample(&posed, s)).collect());
        }
        frames.push(clip);
    }
    let rest: Vec<Option<Sample>> = sources.iter().map(|s| sample(doc, s)).collect();
    let up = Affine::FLIP_Y;
    let mut parts = Vec::new();
    // For each part, the contour of every frame of every clip.
    let mut shown: Vec<Vec<Vec<f64>>> = vec![Vec::new(); doc.animations.len()];
    for (k, s) in sources.iter().enumerate() {
        let n = &doc.nodes[s.node];
        let first = rest[k].as_ref().map(|r| r.path.clone()).unwrap_or_default();
        let mut kept: Vec<BezPath> = vec![first.clone()];
        let mut per_clip: Vec<Vec<f64>> = Vec::new();
        for clip in &frames {
            let mut track = Vec::with_capacity(clip.len());
            for frame in clip {
                let path = frame[k].as_ref().map_or(&first, |f| &f.path);
                let at = match kept.iter().position(|p| same(p, path)) {
                    Some(i) => i,
                    None => {
                        kept.push(path.clone());
                        kept.len() - 1
                    }
                };
                track.push(at as f64);
            }
            per_clip.push(track);
        }
        if kept.len() > 1 && kept.windows(2).any(|w| w[0].elements().len() != w[1].elements().len()) {
            warnings.push(format!("«{}»: форма меняет число точек по ходу клипа — движок сведёт контуры сам, перетекание может отличаться", n.id));
        }
        for (c, track) in per_clip.into_iter().enumerate() {
            shown[c].push(track);
        }
        let gradient = (!s.stroke).then(|| n.gradient.as_ref().filter(|g| g.colors.len() >= 2)).flatten();
        parts.push(ClipPart {
            id: if s.stroke { format!("{}-stroke", n.id) } else { n.id.clone() },
            fill_rule: if n.even_odd && !s.stroke { "evenodd" } else { "nonzero" }.into(),
            color: gradient.is_none().then(|| "#ffffff".into()),
            alpha: gradient.is_none().then_some(1.0),
            gradient: gradient.map(|g| morph_gradient(g, &first)),
            contours: kept.iter().map(|p| crate::path_to_d(&rounded(&(up * p.clone())))).collect(),
            from_stroke: s.stroke,
        });
    }
    let clips = doc
        .animations
        .iter()
        .enumerate()
        .map(|(c, a)| {
            let tracks = sources
                .iter()
                .enumerate()
                .map(|(k, _)| {
                    let stiff = parts[k].contours.len() == 1;
                    fn at<'a>(f: &'a [Option<Sample>], rest: &'a [Option<Sample>], k: usize) -> Option<&'a Sample> {
                        f[k].as_ref().or(rest[k].as_ref())
                    }
                    Track {
                        transform: once(frames[c].iter().map(|f| at(f, &rest, k).map_or([0.0; 6], |s| board_place(doc, s.place))).collect()),
                        tint: once(frames[c].iter().map(|f| at(f, &rest, k).map_or("#ffffff00".into(), |s| rgba(s.tint))).collect()),
                        morph: if stiff { Vec::new() } else { once(shown[c][k].clone()) },
                    }
                })
                .collect();
            let placed = |pick: fn(&motif_core::Node) -> bool, outline: bool| -> Vec<Placed> {
                doc.nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| pick(n))
                    .map(|(i, n)| Placed {
                        name: n.name.clone().unwrap_or_else(|| n.id.clone()),
                        contours: if outline { n.path().map(|p| vec![crate::path_to_d(&rounded(&(up * p)))]).unwrap_or_default() } else { Vec::new() },
                        transform: once(
                            (0..frames[c].len())
                                .map(|f| {
                                    let posed = a.pose(doc, (f as f64 / fps).min(a.duration));
                                    board_place(&posed, posed.world_transform(i))
                                })
                                .collect(),
                        ),
                    })
                    .collect()
            };
            Clip {
                id: doc.ids.get(IdKind::Animation, "", &a.name).map(str::to_string),
                name: a.name.clone(),
                duration: a.duration,
                looping: a.looping,
                tracks,
                events: a
                    .events
                    .iter()
                    .map(|e| ClipEvent { name: e.name.clone(), time: round(e.time), data: e.data.iter().map(|(k, v)| (k.clone(), json(v))).collect() })
                    .collect(),
                sockets: placed(|n| n.socket, false),
                areas: placed(|n| n.area, true),
            }
        })
        .collect();
    let file = ClipsFile {
        format: REYVEC_CLIPS_FORMAT.into(),
        version: REYVEC_CLIPS_VERSION,
        y: "up".into(),
        units: "px".into(),
        board: doc.artboard.name.clone(),
        size: [doc.artboard.width, doc.artboard.height],
        fps,
        parts,
        clips,
    };
    (file, warnings)
}

/// The file as JSON text, and the warnings.
pub fn reyvec_clips_json(doc: &Document, fps: f64) -> (String, Vec<String>) {
    let (file, warnings) = reyvec_clips(doc, fps);
    (file.to_json(), warnings)
}

/// The painted things of the board in drawing order, with a warning for what will look different.
fn sources(doc: &Document, warnings: &mut Vec<String>) -> Vec<Source> {
    let mut out = Vec::new();
    for (i, n) in doc.nodes.iter().enumerate() {
        if matches!(n.kind, ShapeKind::Group | ShapeKind::Bone) || n.area || n.absorbed {
            continue;
        }
        let name = format!("«{}»", n.id);
        let mut lost = Vec::new();
        if n.shadow.is_some() || n.inset.is_some() || n.elevation > 0.0 {
            lost.push("тень");
        }
        if n.glow.is_some() {
            lost.push("свечение");
        }
        if n.blur > 0.0 {
            lost.push("размытие");
        }
        if n.noise.is_some() {
            lost.push("шум");
        }
        if !n.dash.is_empty() {
            lost.push("пунктир");
        }
        if !n.outlines.is_empty() {
            lost.push("слои обводки");
        }
        if n.blend != motif_core::Blend::Normal {
            lost.push("режим наложения");
        }
        if n.stroke_gradient.is_some() {
            lost.push("градиент обводки");
        }
        if n.parent.is_some_and(|p| doc.nodes[p].clip) {
            lost.push("маска группы");
        }
        if n.emit.is_some() || n.particles.is_some() || n.rope.is_some() || n.fluid.is_some() {
            warnings.push(format!("{name}: частицы, верёвки и жидкости в клипы пока не запекаются — пропущено"));
            continue;
        }
        if !lost.is_empty() {
            warnings.push(format!("{name}: движок нарисует без эффектов: {}", lost.join(", ")));
        }
        if n.fill.is_some() || n.gradient.is_some() {
            out.push(Source { node: i, stroke: false });
        }
        if n.stroke.is_some() && n.stroke_width > 0.0 {
            out.push(Source { node: i, stroke: true });
        }
    }
    if doc.nodes.iter().any(|n| n.on.is_some() || n.behind.is_some()) {
        warnings.push("Детали на шаре и «за другой деталью» меняют порядок по ходу клипа, а в клипах порядок один — проверьте кадр в движке".into());
    }
    out
}

/// A painted thing at a pose: its outline in its own units, where it stands, its colour.
fn sample(doc: &Document, s: &Source) -> Option<Sample> {
    let n = &doc.nodes[s.node];
    let path = n.path()?;
    let visible = doc.is_drawn(s.node);
    let alpha = if visible { doc.world_opacity(s.node).clamp(0.0, 1.0) } else { 0.0 };
    let (path, color) = if s.stroke {
        let cap = match n.cap {
            Cap::Butt => motif_core::kurbo::Cap::Butt,
            Cap::Round => motif_core::kurbo::Cap::Round,
            Cap::Square => motif_core::kurbo::Cap::Square,
        };
        let join = match n.join {
            Join::Miter => motif_core::kurbo::Join::Miter,
            Join::Round => motif_core::kurbo::Join::Round,
            Join::Bevel => motif_core::kurbo::Join::Bevel,
        };
        let style = Stroke::new(n.stroke_width).with_caps(cap).with_join(join);
        (motif_core::kurbo::stroke(path.iter(), &style, &StrokeOpts::default(), 0.05), n.stroke?)
    } else {
        // A gradient carries its own colours: the tint only fades it.
        let color = if n.gradient.as_ref().is_some_and(|g| g.colors.len() >= 2) {
            Color::WHITE
        } else {
            n.fill.or(n.gradient.as_ref().and_then(|g| g.colors.first().copied()))?
        };
        (path, color)
    };
    let a = (color.a as f64 / 255.0 * alpha * 255.0).round() as u8;
    Some(Sample { path, place: doc.world_transform(s.node), tint: Color { a, ..color } })
}

/// From a part's own units (y up) to the board's (y up, from the bottom-left corner).
fn board_place(doc: &Document, world: Affine) -> [f64; 6] {
    let up = Affine::FLIP_Y;
    (Affine::translate((0.0, doc.artboard.height)) * up * world * up).as_coeffs().map(round)
}

/// Whether two outlines are the same frame: the same points, none further apart than [`SAME`].
fn same(a: &BezPath, b: &BezPath) -> bool {
    let (a, b) = (a.elements(), b.elements());
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            let pts = |el: &PathEl| -> Vec<Point> {
                match *el {
                    PathEl::MoveTo(p) | PathEl::LineTo(p) => vec![p],
                    PathEl::QuadTo(p, q) => vec![p, q],
                    PathEl::CurveTo(p, q, r) => vec![p, q, r],
                    PathEl::ClosePath => vec![],
                }
            };
            let (px, py) = (pts(x), pts(y));
            px.len() == py.len() && px.iter().zip(&py).all(|(p, q)| p.distance(*q) <= SAME)
        })
}

/// One value when every frame has the same.
fn once<T: PartialEq + Clone>(mut v: Vec<T>) -> Vec<T> {
    if v.windows(2).all(|w| w[0] == w[1]) {
        v.truncate(1);
    }
    v
}

fn rgba(c: Color) -> String {
    format!("{}{:02x}", hex(c), c.a)
}

fn json(v: &EventValue) -> serde_json::Value {
    match v {
        EventValue::Number(n) => serde_json::json!(n),
        EventValue::Bool(b) => serde_json::json!(b),
        EventValue::Text(t) => serde_json::json!(t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(src: &str) -> Document {
        crate::parse(src).unwrap().doc
    }

    #[test]
    fn a_moving_shape_is_one_contour_and_a_track_of_places() {
        let d = doc(
            "artboard \"A\" 200x100\nrect box at 50 50 size 20 10 fill #ff0000 opacity 0.5\nanim Go 1s {\n  box.x 0: 50 linear | 1: 150\n  event hit 0.5 damage=2\n}\n",
        );
        let (file, warnings) = reyvec_clips(&d, 10.0);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((file.parts.len(), file.parts[0].contours.len(), file.parts[0].color.as_deref()), (1, 1, Some("#ffffff")));
        let clip = &file.clips[0];
        let t = &clip.tracks[0];
        assert_eq!(t.transform.len(), 11, "0..=1 s at 10 frames a second");
        // x 50 → 150 on the board; y 50 from the top is 50 from the bottom of a 100 high board.
        assert_eq!((t.transform[0][4], t.transform[0][5]), (50.0, 50.0));
        assert_eq!(t.transform[10][4], 150.0);
        assert_eq!(t.tint, ["#ff000080"], "the colour and the opacity ride on the tint, unchanged");
        assert!(t.morph.is_empty());
        assert_eq!((clip.events[0].name.as_str(), clip.events[0].time, clip.events[0].data["damage"].clone()), ("hit", 0.5, serde_json::json!(2.0)));
    }

    #[test]
    fn a_bending_shape_keeps_the_frames_that_differ_and_a_stroke_becomes_a_fill() {
        let d = doc(concat!(
            "artboard \"A\" 300x200\n",
            "bone arm at 100 100 len 80\n",
            "rect sleeve at 140 100 size 80 20 fill #00ff00 stroke #000000 2 skin arm\n",
            "anim Bend 1s {\n  arm.rot 0: 0 linear | 1: 60\n}\n",
        ));
        let (file, _) = reyvec_clips(&d, 4.0);
        let fill = file.parts.iter().find(|p| p.id == "sleeve").unwrap();
        let stroke = file.parts.iter().find(|p| p.id == "sleeve-stroke").unwrap();
        assert!(stroke.from_stroke);
        let t = &file.clips[0].tracks[0];
        assert_eq!(fill.contours.len(), 5, "the skin bends on every frame of the turn");
        assert_eq!(t.morph, [0.0, 1.0, 2.0, 3.0, 4.0], "a morph number on every frame of a bending part");
        let parsed: ClipsFile = serde_json::from_str(&file.to_json()).unwrap();
        assert_eq!(parsed, file, "the file reads back as written");
    }

    #[test]
    fn effects_the_engine_cannot_draw_are_named() {
        let d = doc("artboard \"A\" 100x100\nrect r size 10 fill #fff shadow 0 4 8 #00000066 dash 4 2 stroke #000 1\nanim I 1s {\n  r.x 0: 10 | 1: 20\n}\n");
        let (_, warnings) = reyvec_clips(&d, 10.0);
        assert!(warnings.iter().any(|w| w.contains("тень") && w.contains("пунктир")), "{warnings:?}");
    }

    #[test]
    fn the_platformer_hero_bakes_with_every_clip() {
        let d = doc(include_str!("../../../examples/character-platformer.msc"));
        let (file, _) = reyvec_clips(&d, REYVEC_CLIPS_FPS);
        assert_eq!(file.clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Idle", "Walk", "Run", "Jump"]);
        assert!(file.parts.len() > 100, "{} parts", file.parts.len());
        assert!(file.clips.iter().all(|c| c.tracks.len() == file.parts.len()));
        let json = file.to_json();
        assert!(json.len() < 8_000_000, "{} bytes", json.len());
    }
}
