//! Tools of the graph editor: the speed view of a curve and one-click handle shapes for the
//! picked keys («Авто», «Плоско», «Плавно»), the way Spine and After Effects offer them.
//!
//! A segment's curve is stored on the key that starts it as a cubic Bézier in the segment's own
//! unit square: x is the share of the segment's time, y the share of its change in value. The
//! out-handle of a key is the first pair of the segment after it, the in-handle the second pair of
//! the segment before it.

use crate::app::{App, KeyRef};
use motif_core::{Ease, Track};

/// Seconds apart of the two samples a speed is measured from.
const SPEED_STEP: f64 = 1.0 / 240.0;

/// Keys closer than this (in seconds) stand at the same time.
const SAME_TIME: f64 = 0.005;

/// How a key's handles are shaped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HandleShape {
    /// Smooth through the key: the slope runs from the previous key to the next; a peak, a dip
    /// and the first and last keys stay flat, so the curve never overshoots its keys.
    Auto,
    /// The motion stops at the key: flat handles of a third of the segment.
    Flat,
    /// A soft stop: flat handles reaching 60% into the segment.
    Ease,
}

impl HandleShape {
    pub(crate) const ALL: [HandleShape; 3] = [HandleShape::Auto, HandleShape::Flat, HandleShape::Ease];

    pub(crate) fn label(self) -> &'static str {
        match self {
            HandleShape::Auto => "Авто",
            HandleShape::Flat => "Плоско",
            HandleShape::Ease => "Плавно",
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            HandleShape::Auto => "Плавно сквозь ключ: наклон от соседнего ключа к соседнему. На пиках и в крайних ключах — ровно, без перелёта",
            HandleShape::Flat => "Движение останавливается в ключе: ровные ручки на треть промежутка",
            HandleShape::Ease => "Мягкая остановка: ровные ручки на 60% промежутка",
        }
    }

    /// How far into the segment the handle reaches.
    fn reach(self) -> f64 {
        match self {
            HandleShape::Auto | HandleShape::Flat => 1.0 / 3.0,
            HandleShape::Ease => 0.6,
        }
    }
}

/// Speed of a numeric track at `t` in units per second, measured over a short span inside
/// `0..=dur`.
pub(crate) fn speed_at(track: &Track, t: f64, dur: f64) -> Option<f64> {
    let a = (t - SPEED_STEP).max(0.0);
    let b = (t + SPEED_STEP).min(dur.max(0.0));
    if b - a < 1e-9 {
        return Some(0.0);
    }
    let va = track.sample(a)?.as_num()?;
    let vb = track.sample(b)?.as_num()?;
    Some((vb - va) / (b - a))
}

/// The lowest and highest speed a track reaches, always including standing still.
pub(crate) fn speed_range(track: &Track, dur: f64) -> (f64, f64) {
    let (mut lo, mut hi) = (0.0f64, 0.0f64);
    for i in 0..=400 {
        if let Some(s) = speed_at(track, dur * i as f64 / 400.0, dur) {
            lo = lo.min(s);
            hi = hi.max(s);
        }
    }
    if hi - lo < 1e-6 {
        return (-1.0, 1.0);
    }
    let pad = (hi - lo) * 0.08;
    (lo - pad, hi + pad)
}

/// The slope (value per second) the handles of key `i` get.
fn slope(keys: &[(f64, f64)], i: usize, shape: HandleShape) -> f64 {
    if shape != HandleShape::Auto || i == 0 || i + 1 >= keys.len() {
        return 0.0;
    }
    let ((t0, v0), (_, v), (t1, v1)) = (keys[i - 1], keys[i], keys[i + 1]);
    // A peak or a dip stays flat: anything else would overshoot it.
    if (v - v0) * (v1 - v) <= 0.0 || t1 - t0 < 1e-9 {
        return 0.0;
    }
    (v1 - v0) / (t1 - t0)
}

/// Two decimals, as the script writes handles; `-0` becomes `0`.
fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0 + 0.0
}

/// New curves of `track` with the handles of the keys at `picked` shaped: for each segment that
/// one of them touches, the time of the key that starts it and its new curve. Segments that hold,
/// spring or step keep their curve.
pub(crate) fn shaped_curves(track: &Track, picked: &[f64], shape: HandleShape) -> Vec<(f64, Ease)> {
    let keys: Vec<(f64, f64)> = track.keys.iter().filter_map(|k| Some((k.time, k.value.as_num()?))).collect();
    if keys.len() != track.keys.len() {
        return Vec::new();
    }
    let is_picked = |t: f64| picked.iter().any(|p| (p - t).abs() < SAME_TIME);
    let reach = shape.reach();
    let mut out = Vec::new();
    for seg in 0..keys.len().saturating_sub(1) {
        let ((t0, v0), (t1, v1)) = (keys[seg], keys[seg + 1]);
        let (start, end) = (is_picked(t0), is_picked(t1));
        let Some(mut h) = track.keys[seg].ease.handles() else { continue };
        if !(start || end) || t1 - t0 < 1e-9 {
            continue;
        }
        let dv = v1 - v0;
        // The handle's height for a slope, as a share of the segment's change.
        let rise = |s: f64| if dv.abs() < 1e-9 { 0.0 } else { (s * reach * (t1 - t0) / dv).clamp(-2.0, 3.0) };
        if start {
            h[0] = reach;
            h[1] = rise(slope(&keys, seg, shape));
        }
        if end {
            h[2] = 1.0 - reach;
            h[3] = 1.0 - rise(slope(&keys, seg + 1, shape));
        }
        out.push((t0, Ease::Cubic(h.map(round2))));
    }
    out
}

impl App {
    /// Shapes the handles of every picked key of the current clip, as one undo step.
    pub(crate) fn shape_handles(&mut self, shape: HandleShape) {
        if !self.can_edit() {
            return;
        }
        let Some(name) = self.anim.clone() else { return };
        let Some(anim) = self.scene.doc.animations.iter().find(|a| a.name == name).cloned() else { return };
        let mut curves: Vec<(KeyRef, Ease)> = Vec::new();
        for track in &anim.tracks {
            let picked: Vec<f64> = self.sel_keys.iter().filter(|k| k.node == track.node && k.prop == track.prop).map(|k| k.time).collect();
            if picked.is_empty() {
                continue;
            }
            for (time, ease) in shaped_curves(track, &picked, shape) {
                curves.push((KeyRef { node: track.node.clone(), prop: track.prop, time }, ease));
            }
        }
        if curves.is_empty() {
            self.status = "Ручки есть только у числовых ключей с соседом: выберите такие ключи".into();
            return;
        }
        let base = self.path.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf());
        let mut source = self.src.clone();
        for (key, ease) in &curves {
            let Ok(scene) = motif_script::parse_in(&source, base.as_deref()) else { return };
            let Some(next) = motif_script::set_keys_ease(&source, &scene, &name, std::slice::from_ref(key), &ease.script()) else { return };
            source = next;
        }
        if self.apply_once("handles", Some(source)) {
            self.status = format!("Ручки «{}»: {} промежутков", shape.label(), curves.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(src_keys: &str) -> Track {
        let src = format!("artboard \"A\" 100x100\nrect a size 10 10\nanim Go 2s {{\n  a.x {src_keys}\n}}\n");
        motif_script::parse(&src).unwrap().doc.animations[0].tracks[0].clone()
    }

    #[test]
    fn flat_handles_stop_the_motion_at_the_key() {
        let t = track("0: 0 linear | 1: 100 linear | 2: 0 linear");
        let out = shaped_curves(&t, &[1.0], HandleShape::Flat);
        // Both segments touch the middle key: the one before gets a flat in-handle, the one after
        // a flat out-handle; the far ends stay as they were (linear).
        assert_eq!(out, [(0.0, Ease::Cubic([0.0, 0.0, 0.67, 1.0])), (1.0, Ease::Cubic([0.33, 0.0, 1.0, 1.0]))]);
        let shaped = with_curves(&t, &out);
        assert!(speed_at(&shaped, 1.0, 2.0).unwrap().abs() < 1.0, "почти стоит в ключе");
        assert!(speed_at(&t, 0.99, 2.0).unwrap() > 90.0, "без ручек нёсся бы на полной скорости");
    }

    #[test]
    fn auto_runs_smoothly_through_a_key_on_a_slope_and_stays_flat_on_a_peak() {
        let t = track("0: 0 linear | 1: 50 linear | 2: 100 linear");
        let out = with_curves(&t, &shaped_curves(&t, &[1.0], HandleShape::Auto));
        let (before, after) = (speed_at(&out, 0.98, 2.0).unwrap(), speed_at(&out, 1.02, 2.0).unwrap());
        assert!((before - 50.0).abs() < 3.0 && (after - 50.0).abs() < 3.0, "без излома: {before} и {after}");

        let peak = track("0: 0 linear | 1: 100 linear | 2: 0 linear");
        let out = shaped_curves(&peak, &[1.0], HandleShape::Auto);
        assert_eq!(out[0].1, Ease::Cubic([0.0, 0.0, 0.67, 1.0]), "пик не перелетает");
    }

    #[test]
    fn ease_reaches_further_and_hold_keeps_its_curve() {
        let t = track("0: 0 | 1: 100 hold | 2: 0");
        let out = shaped_curves(&t, &[0.0, 1.0, 2.0], HandleShape::Ease);
        assert_eq!(out, [(0.0, Ease::Cubic([0.6, 0.0, 0.4, 1.0]))], "сегмент с hold не трогается");
    }

    #[test]
    fn speed_range_always_includes_standing_still() {
        let t = track("0: 10 linear | 2: 30 linear");
        let (lo, hi) = speed_range(&t, 2.0);
        assert!(lo < 0.0 && hi > 10.0, "{lo}..{hi}");
        assert_eq!(speed_range(&track("0: 5 | 2: 5"), 2.0), (-1.0, 1.0));
    }

    #[test]
    fn shaping_handles_in_the_editor_is_one_undo_step() {
        let mut app =
            crate::app::editing_tests::fixture("artboard \"A\" 100x100\nrect a size 10 10\nanim Go 2s {\n  a.x 0: 0 linear | 1: 100 linear | 2: 0 linear\n}\n");
        app.set_workspace(crate::workspace::Workspace::Animate);
        app.select_anim("Go".into());
        let undo = app.undo.len();
        app.sel_keys = vec![KeyRef { node: "a".into(), prop: motif_core::Prop::X, time: 1.0 }];
        app.shape_handles(HandleShape::Flat);
        assert!(app.src.contains("a.x 0: 0 cubic 0 0 0.67 1 | 1: 100 cubic 0.33 0 1 1 | 2: 0 linear"), "{}", app.src);
        assert_eq!(app.undo.len(), undo + 1);
    }

    fn with_curves(t: &Track, curves: &[(f64, Ease)]) -> Track {
        let mut t = t.clone();
        for (time, ease) in curves {
            let k = t.keys.iter_mut().find(|k| (k.time - time).abs() < SAME_TIME).unwrap();
            k.ease = *ease;
        }
        t
    }
}
