//! «Смешивание по числу» in the state panel of the machine: a state that mixes several
//! animations by a number input (`state Move blend speed Walk 0 Run 1`).

use crate::app::App;
use crate::theme::{self, ButtonKind, FAINT, MUTED};
use egui::{RichText, Ui};
use motif_core::{InputKind, Machine, StateBlend};

/// What the user changed in the blend rows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BlendEdit {
    /// Turn the state into a blend state.
    Start,
    /// Back to one animation: the first.
    Stop,
    Input(String),
    Anim(usize, String),
    Value(usize, f64),
    Add,
    Remove(usize),
}

/// The blend of a state after `edit`, or `None` to play one animation. `anims` are the scene's
/// animations, `number_input` the first number input of the machine (`None`: one is added).
pub(crate) fn edited_blend(current: Option<&StateBlend>, anim: &str, anims: &[String], number_input: Option<&str>, edit: &BlendEdit) -> Option<StateBlend> {
    let mut b = match (current, edit) {
        (_, BlendEdit::Stop) => return None,
        (None, BlendEdit::Start) => {
            let other = anims.iter().find(|a| a.as_str() != anim).map_or(anim, String::as_str);
            StateBlend { input: number_input.unwrap_or("speed").to_string(), points: vec![(anim.to_string(), 0.0), (other.to_string(), 1.0)] }
        }
        (Some(b), _) => b.clone(),
        (None, _) => return None,
    };
    match edit {
        BlendEdit::Input(name) => b.input = name.clone(),
        BlendEdit::Anim(i, name) => {
            if let Some(p) = b.points.get_mut(*i) {
                p.0 = name.clone();
            }
        }
        BlendEdit::Value(i, v) => {
            if let Some(p) = b.points.get_mut(*i) {
                p.1 = *v;
            }
        }
        BlendEdit::Add => {
            let (a, v) = b.points.last().cloned().unwrap_or((anim.to_string(), 0.0));
            b.points.push((a, v + 1.0));
        }
        BlendEdit::Remove(i) if b.points.len() > 2 => {
            b.points.remove(*i);
        }
        _ => {}
    }
    b.points.sort_by(|x, y| x.1.total_cmp(&y.1));
    Some(b)
}

impl App {
    /// The rows of a blend state: its input and its animations with their values.
    pub(crate) fn blend_rows(&self, ui: &mut Ui, m: &Machine, i: usize) -> Option<BlendEdit> {
        let b = m.states[i].blend.as_ref()?;
        let mut edit = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Смешивать по").size(12.0).color(MUTED));
            egui::ComboBox::from_id_salt(("blend-input", i)).width(120.0).selected_text(&b.input).show_ui(ui, |ui| {
                for input in m.inputs.iter().filter(|x| x.kind == InputKind::Number) {
                    if ui.selectable_label(input.name == b.input, &input.name).clicked() {
                        edit = Some(BlendEdit::Input(input.name.clone()));
                    }
                }
            });
        });
        for (k, (anim, at)) in b.points.iter().enumerate() {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("blend-anim", i, k)).width(120.0).selected_text(anim).show_ui(ui, |ui| {
                    for a in &self.scene.doc.animations {
                        if ui.selectable_label(&a.name == anim, &a.name).clicked() {
                            edit = Some(BlendEdit::Anim(k, a.name.clone()));
                        }
                    }
                });
                ui.label(RichText::new("при").size(12.0).color(MUTED));
                let mut v = *at;
                if ui
                    .add(egui::DragValue::new(&mut v).speed(0.05).max_decimals(3))
                    .on_hover_text("Значение входа, при котором играет только эта анимация")
                    .changed()
                {
                    edit = Some(BlendEdit::Value(k, v));
                }
                if b.points.len() > 2 && ui.small_button("×").on_hover_text("Убрать эту анимацию из смеси").clicked() {
                    edit = Some(BlendEdit::Remove(k));
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if theme::button(ui, "+ Анимация", ButtonKind::Normal).clicked() {
                edit = Some(BlendEdit::Add);
            }
            if theme::button(ui, "Одна анимация", ButtonKind::Normal).on_hover_text("Оставить только первую анимацию").clicked()
            {
                edit = Some(BlendEdit::Stop);
            }
        });
        ui.label(
            RichText::new(
                "Между значениями играют обе соседние анимации по одним часам: циклы одной длины идут в такт. «at end» и события — у анимации с большей долей",
            )
            .size(11.0)
            .color(FAINT),
        );
        edit
    }

    /// Writes a change of the blend rows; turning blending on adds `input speed 0` when the
    /// machine has no number input yet.
    pub(crate) fn blend_edit(&mut self, m: &Machine, i: usize, edit: BlendEdit) {
        let anims: Vec<String> = self.scene.doc.animations.iter().map(|a| a.name.clone()).collect();
        let number = m.inputs.iter().find(|x| x.kind == InputKind::Number).map(|x| x.name.clone());
        let s = &m.states[i];
        let blend = edited_blend(s.blend.as_ref(), &s.anim, &anims, number.as_deref(), &edit);
        let kind = if matches!(edit, BlendEdit::Value(..)) { "machine-blend-value" } else { "machine-blend" };
        let add_input = blend.is_some() && number.is_none();
        let ok = self.machine_edit(kind, |m| {
            if add_input {
                m.inputs.push(motif_core::Input { name: "speed".into(), kind: InputKind::Number, default: 0.0 });
            }
            let s = &mut m.states[i];
            if let Some(b) = &blend {
                s.anim = b.points[0].0.clone();
            }
            s.blend = blend.clone();
        });
        if ok && edit == BlendEdit::Start {
            self.status = format!("«{}» смешивает анимации по входу «{}»: меняйте его на панели входов", s.name, number.unwrap_or_else(|| "speed".into()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn start_picks_a_second_animation_and_keeps_points_sorted() {
        let anims = names(&["Walk", "Run", "Jump"]);
        let b = edited_blend(None, "Run", &anims, None, &BlendEdit::Start).unwrap();
        assert_eq!(b.input, "speed");
        assert_eq!(b.points, [("Run".to_string(), 0.0), ("Walk".to_string(), 1.0)]);
        let b = edited_blend(Some(&b), "Run", &anims, None, &BlendEdit::Value(0, 2.0)).unwrap();
        assert_eq!(b.points[1], ("Run".to_string(), 2.0), "сортируется по значению");
        let b = edited_blend(Some(&b), "Run", &anims, None, &BlendEdit::Add).unwrap();
        assert_eq!(b.points.len(), 3);
        assert_eq!(b.points[2].1, 3.0);
        let b2 = edited_blend(Some(&b), "Run", &anims, None, &BlendEdit::Remove(0)).unwrap();
        assert_eq!(b2.points.len(), 2);
        let b3 = edited_blend(Some(&b2), "Run", &anims, None, &BlendEdit::Remove(0)).unwrap();
        assert_eq!(b3.points.len(), 2, "меньше двух не бывает");
        assert_eq!(edited_blend(Some(&b3), "Run", &anims, None, &BlendEdit::Stop), None);
    }

    #[test]
    fn turning_blending_on_in_the_editor_adds_a_number_input() {
        let src = "artboard \"A\" 100x100\nrect a size 10 10\nanim Walk 1s loop {\n  a.x 0: 0 | 1: 10\n}\nanim Run 1s loop {\n  a.x 0: 0 | 1: 30\n}\nmachine Hero {\n  state Walk\n}\n";
        let mut app = crate::app::editing_tests::fixture(src);
        let m = app.scene.doc.machine("Hero").unwrap().clone();
        app.blend_edit(&m, 0, BlendEdit::Start);
        assert!(app.src.contains("input speed 0"), "{}", app.src);
        assert!(app.src.contains("state Walk blend speed Walk 0 Run 1"), "{}", app.src);
        let m = app.scene.doc.machine("Hero").unwrap().clone();
        app.blend_edit(&m, 0, BlendEdit::Stop);
        assert!(app.src.contains("  state Walk\n"), "{}", app.src);
    }
}
