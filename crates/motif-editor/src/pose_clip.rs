//! Поза в буфер: «Копировать позу» запоминает значения всех анимированных свойств выделенного
//! (с его детьми; без выделения — всего клипа) в текущем времени, «Вставить позу» пишет их
//! ключами в другое время. «Вставить с обменом сторон» меняет местами парные детали —
//! `arm_front` ↔ `arm_back`, `eye_l` ↔ `eye_r`, `left` ↔ `right`: вторая половина шага — это
//! первая с переставленными ногами. Каждая вставка — одно действие отмены.

use crate::app::App;
use motif_core::{Animation, Document, Prop, Value};
use motif_script::set_key;

/// Скопированная поза: из какого клипа и значения свойств.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PoseClip {
    pub anim: String,
    pub values: Vec<(String, Prop, Value)>,
}

/// Значения всех дорожек клипа в момент `time`: только узлов внутри `root` (сам узел и его
/// дети), если он задан.
pub(crate) fn pose_at(doc: &Document, anim: &Animation, root: Option<&str>, time: f64) -> Vec<(String, Prop, Value)> {
    let root = root.and_then(|r| doc.index_of(r));
    let inside = |id: &str| {
        let Some(root) = root else { return true };
        let mut at = doc.index_of(id);
        while let Some(i) = at {
            if i == root {
                return true;
            }
            at = doc.nodes[i].parent;
        }
        false
    };
    anim.tracks.iter().filter(|t| inside(&t.node)).filter_map(|t| Some((t.node.clone(), t.prop, t.sample(time)?))).collect()
}

/// Парная деталь: в имени, разбитом на части по `_` и `-`, стороны меняются местами
/// (front ↔ back, left ↔ right, l ↔ r). `None`, если в имени нет стороны.
pub(crate) fn counterpart(id: &str) -> Option<String> {
    let swap = |w: &str| -> Option<&'static str> {
        Some(match w {
            "front" => "back",
            "back" => "front",
            "left" => "right",
            "right" => "left",
            "l" => "r",
            "r" => "l",
            "L" => "R",
            "R" => "L",
            "Front" => "Back",
            "Back" => "Front",
            "Left" => "Right",
            "Right" => "Left",
            _ => return None,
        })
    };
    let mut out = String::with_capacity(id.len());
    let mut swapped = false;
    let mut word = String::new();
    let mut flush = |word: &mut String, out: &mut String| {
        match swap(word) {
            Some(s) => {
                out.push_str(s);
                swapped = true;
            }
            None => out.push_str(word),
        }
        word.clear();
    };
    for c in id.chars() {
        if c == '_' || c == '-' {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    swapped.then_some(out)
}

/// Значения позы с обменом сторон: значение детали уходит её паре, если та есть в сцене.
pub(crate) fn swap_sides(doc: &Document, values: &[(String, Prop, Value)]) -> Vec<(String, Prop, Value)> {
    values
        .iter()
        .map(|(node, prop, value)| {
            let to = counterpart(node).filter(|c| doc.index_of(c).is_some()).unwrap_or_else(|| node.clone());
            (to, *prop, *value)
        })
        .collect()
}

impl App {
    pub(crate) fn copy_pose(&mut self) {
        let Some((anim_name, time)) = self.key_time() else { return };
        let Some(anim) = self.current_anim().cloned() else { return };
        let values = pose_at(&self.scene.doc, &anim, self.selected.as_deref(), time);
        if values.is_empty() {
            self.status = "Копировать нечего: у выделенного нет анимированных свойств".into();
            return;
        }
        self.status = format!("Поза скопирована: {} свойств. Перейдите к другому времени и вставьте", values.len());
        self.pose_clip = Some(PoseClip { anim: anim_name, values });
    }

    /// Пишет скопированную позу ключами в текущее время; `swap` — с обменом сторон.
    pub(crate) fn paste_pose(&mut self, swap: bool) {
        if !self.can_edit() {
            return;
        }
        let Some(clip) = self.pose_clip.clone() else { return };
        let Some((anim_name, time)) = self.key_time() else { return };
        let values = if swap { swap_sides(&self.scene.doc, &clip.values) } else { clip.values.clone() };
        let mut source = self.src.clone();
        for (node, prop, value) in &values {
            let Ok(scene) = motif_script::parse_in(&source, self.path.as_ref().and_then(|p| p.parent())) else { return };
            let Some(next) = set_key(&source, &scene, &anim_name, node, *prop, time, *value) else { continue };
            source = next;
        }
        if source == self.src {
            self.status = "Эта поза уже стоит здесь".into();
            return;
        }
        let what = if swap { "с обменом сторон" } else { "" };
        if self.apply_once("paste-pose", Some(source)) {
            self.clear_draft_pose();
            self.status = format!("Поза вставлена {what}: {} ключей", values.len()).replace("  ", " ");
        }
    }

    /// Строка «Поза: Копировать · Вставить · с обменом сторон» над таймлайном.
    pub(crate) fn pose_clip_row(&mut self, ui: &mut egui::Ui) {
        if self.playing || self.key_time().is_none() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Поза");
            let whom = if self.selected.is_some() { "выделенного и его детей" } else { "всего клипа" };
            if ui.button("Копировать").on_hover_text(format!("Значения анимированных свойств {whom} в этом времени")).clicked()
            {
                self.copy_pose();
            }
            let has = self.pose_clip.is_some();
            if ui.add_enabled(has, egui::Button::new("Вставить")).on_hover_text("Ключи скопированной позы в этом времени, одним действием").clicked()
            {
                self.paste_pose(false);
            }
            if ui
                .add_enabled(has, egui::Button::new("Вставить с обменом сторон"))
                .on_hover_text("Парные детали меняются значениями: front ↔ back, left ↔ right, _l ↔ _r. Вторая половина шага — первая с переставленными ногами")
                .clicked()
            {
                self.paste_pose(true);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_swap_by_whole_name_parts() {
        assert_eq!(counterpart("arm_front").as_deref(), Some("arm_back"));
        assert_eq!(counterpart("thigh_back_bone").as_deref(), Some("thigh_front_bone"));
        assert_eq!(counterpart("eye_l").as_deref(), Some("eye_r"));
        assert_eq!(counterpart("Left-hand").as_deref(), Some("Right-hand"));
        assert_eq!(counterpart("background"), None, "only whole parts of the name");
        assert_eq!(counterpart("head"), None);
    }

    #[test]
    fn a_pose_is_taken_inside_the_selection_and_swapped_to_existing_pairs() {
        let d = motif_script::parse(concat!(
            "artboard \"A\" 100x100\n",
            "group body {\n  rect leg_front size 4 10\n  rect leg_back size 4 10\n  rect tail_l size 2 2\n}\n",
            "rect sun size 4 4\n",
            "anim Walk 1s {\n  leg_front.rot 0: 0 linear | 1: 40\n  leg_back.rot 0: 10\n  tail_l.x 0: 3\n  sun.x 0: 0 linear | 1: 10\n}\n",
        ))
        .unwrap()
        .doc;
        let anim = &d.animations[0];
        let body = pose_at(&d, anim, Some("body"), 0.5);
        assert_eq!(body.len(), 3, "the sun is outside the body: {body:?}");
        assert!(body.contains(&("leg_front".into(), Prop::Rotation, Value::Num(20.0))));
        let swapped = swap_sides(&d, &body);
        assert!(swapped.contains(&("leg_back".into(), Prop::Rotation, Value::Num(20.0))));
        assert!(swapped.contains(&("leg_front".into(), Prop::Rotation, Value::Num(10.0))));
        assert!(swapped.contains(&("tail_l".into(), Prop::X, Value::Num(3.0))), "no tail_r in the scene: stays");
        assert_eq!(pose_at(&d, anim, None, 0.5).len(), 4);
    }
}
