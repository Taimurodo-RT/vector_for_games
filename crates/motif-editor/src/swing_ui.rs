//! Physics on parameters in the parameter panel: which parameter swings after which, and
//! «Запечь в клип», which turns the swing of the open clip into editable keys (Live2D's and
//! Spine 4.3's bake). A clip with keys of its own on the parameter plays those keys.

use crate::app::App;
use crate::theme::{ButtonKind, MUTED};
use egui::{RichText, Ui};
use motif_core::Prop;

impl App {
    /// The physics note under parameter `id`, with the bake button in a clip.
    pub(crate) fn swing_row(&mut self, ui: &mut Ui, id: &str) {
        let Some(p) = self.scene.doc.physics.iter().find(|p| p.output == id) else { return };
        let inputs: Vec<&str> = p.inputs.iter().map(|(i, _)| self.scene.doc.parameter(i).map_or(i.as_str(), |q| q.name.as_str())).collect();
        ui.label(RichText::new(format!("≈ раскачивается от: {}", inputs.join(", "))).size(11.0).color(MUTED))
            .on_hover_text("physics: значение отстаёт от входов на пружине, перехлёстывает и успокаивается");
        let Some(anim) = self.anim.clone() else { return };
        let keyed = self.scene.doc.animation(&anim).is_some_and(|a| a.tracks.iter().any(|t| t.prop == Prop::Parameter && t.node == id));
        if keyed {
            ui.small("В этом клипе у параметра свои ключи: физика здесь не играет.");
        } else if crate::theme::button(ui, "Запечь в клип", ButtonKind::Normal)
            .on_hover_text("Записать раскачку этого клипа ключами: их можно править, физика в клипе больше не играет")
            .clicked()
        {
            self.bake_swing(&anim, id);
        }
    }

    pub(crate) fn bake_swing(&mut self, anim: &str, id: &str) {
        if !self.can_edit() {
            return;
        }
        let out = motif_script::parameters::bake_physics(&self.src, &self.scene, anim, id);
        if self.apply(&format!("bake-{anim}-{id}"), out) {
            let n =
                self.scene.doc.animation(anim).and_then(|a| a.tracks.iter().find(|t| t.prop == Prop::Parameter && t.node == id)).map_or(0, |t| t.keys.len());
            self.status = format!("Раскачка записана в клип {anim}: {n} ключей. Отмена — Ctrl+Z");
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn baking_turns_the_swing_into_keys_and_undo_brings_it_back() {
        let src = "artboard \"A\" 100x100\nparameter turn range -1 1 default 0 value 0\nparameter sway range -1 1 default 0 value 0\nphysics sway from turn spring 2 0.2 gain -2\nrect hair size 10 40\ndriver sway {\n  hair.rot -1: -20 | 0: 0 | 1: 20\n}\nanim Look 2s {\n  turn.value 0: 0 | 0.4: 1\n}\n";
        let mut app = crate::app::editing_tests::fixture(src);
        app.select_anim("Look".into());
        app.bake_swing("Look", "sway");
        let track = app.scene.doc.animation("Look").unwrap().tracks.iter().find(|t| t.node == "sway").cloned().expect("ключи раскачки");
        assert!(track.keys.len() > 4, "{}", track.keys.len());
        assert!(app.src.contains("  sway.value  0: 0 linear |"), "{}", app.src);
        assert!(track.keys.iter().any(|k| k.value.as_num().unwrap() > 0.2), "раскачка видна в ключах");
        app.undo();
        assert_eq!(app.src, src);
    }
}
