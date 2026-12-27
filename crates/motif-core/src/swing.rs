//! Physics on parameters (`physics sway from turn spring 3 0.3 gain 1`), the way Live2D swings
//! hair and earrings: the output parameter follows how far its inputs have run ahead of a
//! spring chasing them. At rest it sits on its neutral value; when the head turns it swings,
//! overshoots and settles back. Stepped with the rest of the simulation in `sim.rs`, so the
//! same time always gives the same pose, and a clip can bake it into keys.

use crate::{Document, Prop, Spring};

/// One `physics` line: `output` swings after the weighted `inputs`.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, PartialEq)]
pub struct ParamPhysics {
    pub output: String,
    /// Input parameters and their weights.
    pub inputs: Vec<(String, f64)>,
    pub spring: Spring,
    /// How far the output swings for a lag of the whole input range: 1 swings it across its
    /// whole range; a negative gain swings it the other way.
    pub gain: f64,
}

/// The spring of one output parameter.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Swing {
    output: String,
    x: f64,
    v: f64,
}

/// Where the inputs of `p` point: each input's distance from its neutral value, as a share
/// of its range, weighted and summed.
fn target(doc: &Document, p: &ParamPhysics) -> f64 {
    p.inputs
        .iter()
        .filter_map(|(id, w)| {
            let q = doc.parameter(id)?;
            let v = if q.value.is_finite() { q.value.clamp(q.min, q.max) } else { q.default };
            Some(w * (v - q.default) / (q.max - q.min).max(1e-9))
        })
        .sum()
}

/// A spring at rest on its inputs for every `physics` of `keys`.
pub(crate) fn swings(keys: &Document) -> Vec<Swing> {
    keys.physics.iter().map(|p| Swing { output: p.output.clone(), x: target(keys, p), v: 0.0 }).collect()
}

/// Moves the springs `dt` seconds towards the inputs `keys` has, in `steps` equal steps. A
/// physics the clip left out (it keys the output itself) stands still.
pub(crate) fn step_swings(swings: &mut [Swing], keys: &Document, dt: f64, steps: usize) {
    let h = dt / steps as f64;
    for s in swings {
        let Some(p) = keys.physics.iter().find(|p| p.output == s.output) else { continue };
        let t = target(keys, p);
        for _ in 0..steps {
            s.v += p.spring.pull(s.x, s.v, t) * h;
            s.x += s.v * h;
        }
    }
}

/// Sets each output parameter from its spring's lag and re-applies what those parameters
/// drive. Only their own responses run again, so node keys elsewhere keep their place.
pub(crate) fn apply_swings(swings: &[Swing], doc: &mut Document) {
    let mut moved = Vec::new();
    for s in swings {
        let Some(p) = doc.physics.iter().find(|p| p.output == s.output) else { continue };
        let lag = target(doc, p) - s.x;
        let Some(out) = doc.parameters.iter_mut().find(|q| q.id == s.output) else { continue };
        out.value = (out.default + p.gain * lag * (out.max - out.min)).clamp(out.min, out.max);
        moved.push(s.output.clone());
    }
    if !moved.is_empty() {
        doc.apply_responses(Some(&moved));
    }
}

/// Takes the motion of the spring with the same output in `old`.
pub(crate) fn carry_swings(new: &mut [Swing], old: &[Swing]) {
    for n in new {
        if let Some(o) = old.iter().find(|o| o.output == n.output) {
            (n.x, n.v) = (o.x, o.v);
        }
    }
}

impl crate::Animation {
    /// The value of parameter `output` as its physics swings it over this clip, `fps` samples
    /// a second, with the samples a straight line between their neighbours would give anyway
    /// dropped (within `tolerance` of the parameter's range). Empty when the parameter has no
    /// physics or this clip keys it itself.
    pub fn bake_physics(&self, doc: &Document, output: &str, fps: f64, tolerance: f64) -> Vec<(f64, f64)> {
        let Some(range) = doc.parameter(output).map(|p| p.max - p.min) else { return Vec::new() };
        if !doc.physics.iter().any(|p| p.output == output) || self.tracks.iter().any(|t| t.prop == Prop::Parameter && t.node == output) {
            return Vec::new();
        }
        let frames = (self.duration * fps).round().max(1.0) as usize;
        let mut cache = crate::SimCache::default();
        let samples: Vec<(f64, f64)> = (0..=frames)
            .map(|f| {
                let t = (f as f64 / fps).min(self.duration);
                let v = self.pose_with(doc, t, &mut cache).parameter(output).map_or(0.0, |p| p.value);
                (t, (v * 1000.0).round() / 1000.0)
            })
            .collect();
        simplify(&samples, tolerance * range)
    }
}

/// Drops the points a straight line between the kept ones passes within `eps` of
/// (Ramer–Douglas–Peucker on values over time). The ends stay.
fn simplify(points: &[(f64, f64)], eps: f64) -> Vec<(f64, f64)> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0, points.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let ((ta, va), (tb, vb)) = (points[a], points[b]);
        let off = |i: usize| {
            let (t, v) = points[i];
            let k = if tb > ta { (t - ta) / (tb - ta) } else { 0.0 };
            (v - (va + (vb - va) * k)).abs()
        };
        if let Some((i, d)) = (a + 1..b).map(|i| (i, off(i))).max_by(|x, y| x.1.total_cmp(&y.1))
            && d > eps
        {
            keep[i] = true;
            stack.push((a, i));
            stack.push((i, b));
        }
    }
    points.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Animation, Artboard, Ease, Keyframe, Node, PoseDriver, PoseParameter, ShapeKind, Track, Value};

    fn param(id: &str) -> PoseParameter {
        PoseParameter { id: id.into(), name: id.into(), min: -1.0, max: 1.0, default: 0.0, value: 0.0 }
    }

    /// A head that turns from -1 to 1 at 0.5 s and stays; `sway` swings a strand of hair.
    fn scene() -> (Document, Animation) {
        let mut d = Document::new(Artboard::default());
        d.nodes.push(Node::new("hair", ShapeKind::Rect));
        d.parameters = vec![param("turn"), param("sway")];
        let k = |time: f64, v: f64| Keyframe { time, value: Value::Num(v), ease: Ease::Hold };
        d.drivers.push(PoseDriver {
            parameter: "sway".into(),
            tracks: vec![Track { node: "hair".into(), prop: Prop::Rotation, keys: vec![k(-1.0, -40.0), k(1.0, 40.0)] }],
        });
        for t in &mut d.drivers[0].tracks {
            for key in &mut t.keys {
                key.ease = Ease::Linear;
            }
        }
        d.physics.push(ParamPhysics { output: "sway".into(), inputs: vec![("turn".into(), 1.0)], spring: Spring { freq: 2.0, damp: 0.2 }, gain: 0.5 });
        let a = Animation {
            name: "Turn".into(),
            duration: 3.0,
            looping: false,
            tracks: vec![Track { node: "turn".into(), prop: Prop::Parameter, keys: vec![k(0.0, -1.0), k(0.5, 1.0)] }],
            events: Vec::new(),
        };
        (d, a)
    }

    #[test]
    fn hair_swings_after_a_turn_and_settles() {
        let (d, a) = scene();
        assert!(d.has_sim());
        let mut cache = crate::SimCache::default();
        let at = |t: f64, cache: &mut crate::SimCache| {
            let p = a.pose_with(&d, t, cache);
            (p.parameter("sway").unwrap().value, p.node("hair").unwrap().rotation)
        };
        assert_eq!(at(0.2, &mut cache).0, 0.0, "до поворота покой");
        let (sway, rot) = at(0.55, &mut cache);
        assert!(sway > 0.3, "голова рванула — волосы отстали: {sway}");
        assert!((rot - sway * 40.0).abs() < 1e-6, "связь параметра работает: {rot}");
        let lows = (60..120).map(|f| at(f as f64 / 60.0, &mut cache).0).fold(f64::MAX, f64::min);
        assert!(lows < 0.0, "перехлёст в обратную сторону: {lows}");
        assert!(at(3.0, &mut cache).0.abs() < 0.03, "успокоились");
        // The same moment from a fresh start gives the same pose.
        assert_eq!(at(1.3, &mut crate::SimCache::default()), at(1.3, &mut cache));
    }

    #[test]
    fn keys_on_the_output_win_and_baking_writes_them() {
        let (d, mut a) = scene();
        let baked = a.bake_physics(&d, "sway", 60.0, 0.005);
        assert!(baked.len() > 6 && baked.len() < 120, "{}", baked.len());
        assert_eq!(baked[0], (0.0, 0.0));
        assert_eq!(baked.last().unwrap().0, 3.0);
        // The baked keys replay the swing closely.
        let swing = |a: &Animation, t: f64| a.pose_with(&d, t, &mut crate::SimCache::default()).parameter("sway").unwrap().value;
        let expect = swing(&a, 0.8);
        a.tracks.push(Track {
            node: "sway".into(),
            prop: Prop::Parameter,
            keys: baked.iter().map(|&(time, v)| Keyframe { time, value: Value::Num(v), ease: Ease::Linear }).collect(),
        });
        assert!((swing(&a, 0.8) - expect).abs() < 0.02, "{} против {expect}", swing(&a, 0.8));
        assert!(a.bake_physics(&d, "sway", 60.0, 0.005).is_empty(), "клип уже ведёт параметр сам");
        // With keys of its own the physics stays out: a frozen key holds.
        a.tracks.last_mut().unwrap().keys = vec![Keyframe { time: 0.0, value: Value::Num(0.25), ease: Ease::Hold }];
        assert_eq!(swing(&a, 0.8), 0.25);
    }

    #[test]
    fn simplify_keeps_corners_and_drops_straight_runs() {
        let pts: Vec<(f64, f64)> = (0..=10).map(|i| (i as f64, if i <= 5 { i as f64 } else { 10.0 - i as f64 })).collect();
        assert_eq!(simplify(&pts, 0.01), [(0.0, 0.0), (5.0, 5.0), (10.0, 0.0)]);
    }
}
