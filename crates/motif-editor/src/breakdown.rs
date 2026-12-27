//! «Промежуток» (breakdown): поза между соседними ключами. На паузе в анимации каждая дорожка
//! выделенного объекта (или, без выделения, вся поза клипа) получает в текущем времени ключ,
//! стоящий на выбранной доле пути от предыдущего ключа к следующему — 50 % ровно посередине,
//! 25 % ближе к прошлой позе. Так аниматор ставит промежуточную позу одним действием и потом
//! правит её, а не собирает из ключей по одному.

use crate::app::App;
use motif_core::{Animation, Prop, Value};
use motif_script::set_key;

/// Ключи ближе этого (в секундах) считаются стоящими в текущем времени.
const SAME_TIME: f64 = 0.005;

/// Значения промежутка: для каждой дорожки клипа `anim` (только узла `node`, если он задан), у
/// которой есть ключ до `time` и ключ после, — значение на доле `share` пути между ними.
pub(crate) fn breakdown(anim: &Animation, node: Option<&str>, time: f64, share: f64) -> Vec<(String, Prop, Value)> {
    anim.tracks
        .iter()
        .filter(|t| node.is_none_or(|n| t.node == n))
        .filter_map(|t| {
            let before = t.keys.iter().rev().find(|k| k.time < time - SAME_TIME)?;
            let after = t.keys.iter().find(|k| k.time > time + SAME_TIME)?;
            let value = match (before.value, after.value) {
                (Value::Num(_), Value::Num(_)) | (Value::Color(_), Value::Color(_)) => before.value.lerp(after.value, share),
                _ => return None,
            };
            Some((t.node.clone(), t.prop, value))
        })
        .collect()
}

impl App {
    /// Ставит промежуток на долю `share` (0…1) одним действием.
    pub(crate) fn key_breakdown(&mut self, share: f64) {
        if !self.can_edit() {
            return;
        }
        let Some((anim_name, time)) = self.key_time() else { return };
        let Some(anim) = self.current_anim().cloned() else { return };
        let node = self.selected.clone();
        let values = breakdown(&anim, node.as_deref(), time, share);
        if values.is_empty() {
            self.status = match &node {
                Some(id) => format!("У «{id}» нет ключей и до, и после этого времени — промежутку не между чем встать"),
                None => "В клипе нет дорожек с ключами и до, и после этого времени".into(),
            };
            return;
        }
        let mut source = self.src.clone();
        for (node, prop, value) in &values {
            let Ok(scene) = motif_script::parse_in(&source, self.path.as_ref().and_then(|p| p.parent())) else { return };
            let Some(next) = set_key(&source, &scene, &anim_name, node, *prop, time, *value) else { return };
            source = next;
        }
        let pct = (share * 100.0).round();
        let whom = node.map_or("всей позы".to_string(), |id| format!("«{id}»"));
        if self.apply_once("breakdown", Some(source)) {
            self.clear_draft_pose();
            self.status = format!("Промежуток {pct} % для {whom}: {} ключей", values.len());
        }
    }

    /// Строка «Промежуток» над таймлайном: кнопки долей и своя доля.
    pub(crate) fn breakdown_row(&mut self, ui: &mut egui::Ui) {
        let Some((_, time)) = self.key_time() else { return };
        let Some(anim) = self.current_anim() else { return };
        if self.playing || breakdown(anim, self.selected.as_deref(), time, 0.5).is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let whom = if self.selected.is_some() { "выделенного" } else { "всей позы" };
            ui.label("Промежуток")
                .on_hover_text(format!("Ключ {whom} между соседними ключами: 0 % — как прошлая поза, 100 % — как следующая. Одно действие, отменяется Ctrl+Z"));
            for (label, share) in [("⅓", 1.0 / 3.0), ("½", 0.5), ("⅔", 2.0 / 3.0)] {
                if ui.button(label).clicked() {
                    self.key_breakdown(share);
                }
            }
            let mut pct = self.breakdown_share * 100.0;
            let r = ui.add(egui::DragValue::new(&mut pct).range(-50.0..=150.0).speed(1.0).suffix(" %"));
            self.breakdown_share = pct / 100.0;
            if ui.button("Поставить").on_hover_text("Ключ на своей доле; больше 100 % — перелёт за следующую позу").clicked()
                || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                self.key_breakdown(self.breakdown_share);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(src: &str) -> motif_core::Document {
        motif_script::parse(src).unwrap().doc
    }

    const SCENE: &str = "artboard \"A\" 200x200\nrect a at 0 0 size 10 10 fill #000000\nrect b at 0 0 size 10 10\nanim Go 2s {\n  a.x 0: 0 | 1: 100\n  a.fill 0: #000000 | 1: #ffffff\n  b.y 0: 10 | 2: 30\n  b.rot 0: 5\n}\n";

    #[test]
    fn a_breakdown_sits_between_the_neighbour_keys() {
        let d = doc(SCENE);
        let anim = &d.animations[0];
        let all = breakdown(anim, None, 0.5, 0.25);
        // b.rot has a key only before: nothing to sit between.
        assert_eq!(all.len(), 3, "{all:?}");
        assert!(all.contains(&("a".into(), Prop::X, Value::Num(25.0))));
        assert!(all.contains(&("b".into(), Prop::Y, Value::Num(15.0))));
        let only_a = breakdown(anim, Some("a"), 0.5, 1.2);
        assert_eq!(only_a.len(), 2);
        assert!(only_a.contains(&("a".into(), Prop::X, Value::Num(120.0))), "past 100 % overshoots");
        // On a key there is no key before-and-after for that track at that time? There is: the
        // key at the current time is skipped and its neighbours are used.
        assert_eq!(breakdown(anim, Some("b"), 1.0, 0.5), [("b".into(), Prop::Y, Value::Num(20.0))]);
        assert!(breakdown(anim, Some("a"), 1.5, 0.5).is_empty(), "after the last key");
    }
}
