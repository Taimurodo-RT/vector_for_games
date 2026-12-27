//! Joysticks in the parameter panel: one square pad that moves two parameters at once
//! (`joystick look "Взгляд" x turn y nod`), like Live2D's controllers and Rive's joysticks.
//! A drag edits both parameters the way their sliders do: in a clip it keys them (with
//! «Автоключ»), in «Настройка» it only tries the pose.

use crate::app::App;
use crate::theme::{self, ACCENT, ButtonKind, FAINT, FG, LINE, MUTED, PANEL_2};
use egui::{Align2, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use motif_core::{Document, Joystick, PoseParameter, Prop, Value};

/// Where the handle sits in a pad of `rect` for parameter values `x` and `y`: right is the
/// maximum of `px`, up the maximum of `py`.
pub(crate) fn pad_pos(rect: Rect, px: &PoseParameter, py: &PoseParameter, x: f64, y: f64) -> Pos2 {
    let u = ((x - px.min) / (px.max - px.min)).clamp(0.0, 1.0) as f32;
    let v = ((y - py.min) / (py.max - py.min)).clamp(0.0, 1.0) as f32;
    pos2(rect.left() + u * rect.width(), rect.bottom() - v * rect.height())
}

/// The parameter values at point `p` of a pad of `rect`, rounded to three decimals.
pub(crate) fn pad_values(rect: Rect, px: &PoseParameter, py: &PoseParameter, p: Pos2) -> (f64, f64) {
    let u = ((p.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) as f64;
    let v = ((rect.bottom() - p.y) / rect.height().max(1.0)).clamp(0.0, 1.0) as f64;
    let round = |n: f64| (n * 1000.0).round() / 1000.0;
    (round(px.min + u * (px.max - px.min)), round(py.min + v * (py.max - py.min)))
}

impl App {
    /// The pads of every joystick, over the parameter values `shown` displays.
    pub(crate) fn joystick_pads(&mut self, ui: &mut Ui, shown: &Document) {
        let mut remove = None;
        for j in &shown.joysticks {
            let (Some(px), Some(py)) = (shown.parameter(&j.x), shown.parameter(&j.y)) else { continue };
            ui.push_id(("joystick", &j.id), |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&j.name).strong());
                    ui.label(RichText::new(format!("{} ↔ · {} ↕", px.name, py.name)).size(11.0).color(MUTED));
                    if ui.small_button("×").on_hover_text("Убрать джойстик (параметры остаются)").clicked() {
                        remove = Some(j.id.clone());
                    }
                });
                let side = ui.available_width().min(170.0);
                let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
                let painter = ui.painter_at(rect.expand(6.0));
                painter.rect(rect, 6.0, PANEL_2, Stroke::new(1.0, LINE), StrokeKind::Inside);
                // The neutral pose as a cross, the current one as the handle.
                let rest = pad_pos(rect, px, py, px.default, py.default);
                painter.line_segment([pos2(rect.left(), rest.y), pos2(rect.right(), rest.y)], Stroke::new(1.0, LINE));
                painter.line_segment([pos2(rest.x, rect.top()), pos2(rest.x, rect.bottom())], Stroke::new(1.0, LINE));
                let at = pad_pos(rect, px, py, px.value, py.value);
                painter.line_segment([rest, at], Stroke::new(1.5, ACCENT.gamma_multiply(0.5)));
                painter.circle(at, 7.0, if resp.dragged() || resp.hovered() { ACCENT } else { FG }, Stroke::new(2.0, PANEL_2));
                painter.text(
                    rect.left_bottom() + vec2(4.0, -3.0),
                    Align2::LEFT_BOTTOM,
                    format!("{} · {}", motif_script::fmt_num(px.value), motif_script::fmt_num(py.value)),
                    theme::mono(10.0),
                    FAINT,
                );
                let resp = resp.on_hover_text("Тяните: вправо — больше первого параметра, вверх — больше второго. Двойной щелчок — нейтрально");
                if resp.double_clicked() {
                    self.edit(&j.x, Prop::Parameter, Value::Num(px.default));
                    self.edit(&j.y, Prop::Parameter, Value::Num(py.default));
                } else if (resp.dragged() || resp.clicked())
                    && let Some(p) = resp.interact_pointer_pos()
                {
                    let (x, y) = pad_values(rect, px, py, p);
                    if (x - px.value).abs() > 1e-9 {
                        self.edit(&j.x, Prop::Parameter, Value::Num(x));
                    }
                    if (y - py.value).abs() > 1e-9 {
                        self.edit(&j.y, Prop::Parameter, Value::Num(y));
                    }
                }
            });
        }
        if let Some(id) = remove
            && self.can_edit()
        {
            let out = motif_script::parameters::delete_joystick(&self.src, &self.scene, &id);
            self.apply("joystick-remove", out);
        }
    }

    /// «+ Джойстик»: two parameters picked from the list become one pad.
    pub(crate) fn joystick_add(&mut self, ui: &mut Ui) {
        let params: Vec<(String, String)> = self.scene.doc.parameters.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
        if params.len() < 2 {
            return;
        }
        let (mut x, mut y) = self.joystick_draft.clone();
        if !params.iter().any(|p| p.0 == x) {
            x = params[0].0.clone();
        }
        if !params.iter().any(|p| p.0 == y) || y == x {
            y = params.iter().find(|p| p.0 != x).map_or_else(String::new, |p| p.0.clone());
        }
        let mut add = false;
        ui.collapsing("+ Джойстик", |ui| {
            ui.small("Одна ручка ведёт два параметра: по горизонтали и по вертикали.");
            for (label, value, salt) in [("↔", &mut x, "joystick-x"), ("↕", &mut y, "joystick-y")] {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(label).color(MUTED));
                    let shown = params.iter().find(|p| &p.0 == value).map_or(value.as_str(), |p| p.1.as_str()).to_string();
                    egui::ComboBox::from_id_salt(salt).width(140.0).selected_text(shown).show_ui(ui, |ui| {
                        for (id, name) in &params {
                            if ui.selectable_label(id == value, name).clicked() {
                                *value = id.clone();
                            }
                        }
                    });
                });
            }
            add = theme::button(ui, "Добавить", ButtonKind::Normal).clicked();
        });
        self.joystick_draft = (x.clone(), y.clone());
        if add && x != y && self.can_edit() {
            let doc = &self.scene.doc;
            let taken = |n: &str| doc.joystick(n).is_some() || doc.parameter(n).is_some() || doc.node(n).is_some();
            let id = motif_script::free_name("stick", taken);
            let j = Joystick { name: format!("{} и {}", name_of(doc, &x), name_of(doc, &y)), id, x, y };
            let out = motif_script::parameters::add_joystick(&self.src, &self.scene, &j);
            if self.apply("joystick-add", out) {
                self.status = format!("Джойстик «{}»: тяните ручку в панели параметров", j.name);
            }
        }
    }
}

fn name_of<'a>(doc: &'a Document, id: &'a str) -> &'a str {
    doc.parameter(id).map_or(id, |p| p.name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn param(min: f64, max: f64) -> PoseParameter {
        PoseParameter { id: "p".into(), name: "p".into(), min, max, default: 0.0, value: 0.0 }
    }

    #[test]
    fn the_pad_maps_right_and_up_to_the_maximum_and_back() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 100.0));
        let (px, py) = (param(-1.0, 1.0), param(0.0, 10.0));
        assert_eq!(pad_pos(rect, &px, &py, 1.0, 10.0), pos2(110.0, 20.0));
        assert_eq!(pad_pos(rect, &px, &py, -1.0, 0.0), pos2(10.0, 120.0));
        assert_eq!(pad_values(rect, &px, &py, pos2(60.0, 70.0)), (0.0, 5.0));
        assert_eq!(pad_values(rect, &px, &py, pos2(500.0, -50.0)), (1.0, 10.0), "за краем — край");
    }

    #[test]
    fn adding_and_removing_a_joystick_in_the_editor() {
        let src = "artboard \"A\" 100x100\nparameter turn \"Поворот\" range -1 1 default 0 value 0\nparameter nod \"Кивок\" range -1 1 default 0 value 0\nrect a size 10 10\n";
        let mut app = crate::app::editing_tests::fixture(src);
        let j = Joystick { id: "look".into(), name: "Взгляд".into(), x: "turn".into(), y: "nod".into() };
        let out = motif_script::parameters::add_joystick(&app.src, &app.scene, &j);
        assert!(app.apply("joystick-add", out));
        assert!(app.src.contains("value 0\njoystick look \"Взгляд\" x turn y nod\nrect a"), "{}", app.src);
        assert_eq!(app.scene.doc.joysticks, [j]);
        let out = motif_script::parameters::delete_joystick(&app.src, &app.scene, "look");
        assert!(app.apply("joystick-remove", out));
        assert_eq!(app.src, src);
    }
}
