//! «Слой поверх» in the machine panel: a machine that plays on top of another one
//! (`machine Arms layer Hero`).

use crate::app::App;
use crate::theme::{FAINT, MUTED};
use egui::{RichText, Ui};
use motif_core::Machine;

impl App {
    /// «Слой поверх»: makes the machine play on top of another one, or on its own.
    pub(crate) fn layer_row(&mut self, ui: &mut Ui, m: &Machine) {
        let doc = &self.scene.doc;
        let bases: Vec<String> = doc.machines.iter().filter(|b| b.name != m.name && b.layer.is_none()).map(|b| b.name.clone()).collect();
        let has_layers = !doc.layers_of(&m.name).is_empty();
        let mut pick: Option<Option<String>> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Слой поверх").size(12.0).color(MUTED));
            ui.add_enabled_ui(!has_layers, |ui| {
                egui::ComboBox::from_id_salt(("machine-layer", &m.name))
                    .width(130.0)
                    .selected_text(m.layer.clone().unwrap_or_else(|| "нет".into()))
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(m.layer.is_none(), "нет").clicked() {
                            pick = Some(None);
                        }
                        for b in &bases {
                            if ui.selectable_label(m.layer.as_deref() == Some(b.as_str()), b).clicked() {
                                pick = Some(Some(b.clone()));
                            }
                        }
                    })
                    .response
                    .on_hover_text(
                        "Слой играет одновременно с другой машиной: его анимации меняют только то, что в них есть ключами (руки стреляют, пока ноги бегут)",
                    )
                    .on_disabled_hover_text("Поверх этой машины уже лежат слои: слой не кладут на слой");
            });
        });
        if let Some(base) = &m.layer {
            ui.label(
                RichText::new(format!("Играет поверх «{base}»: запустите «{base}», чтобы увидеть их вместе. Входы с теми же именами слой берёт у «{base}»"))
                    .size(11.0)
                    .color(FAINT),
            );
        }
        if let Some(base) = pick
            && base != m.layer
            && self.can_edit()
        {
            let out = motif_script::set_machine_layer(&self.src, &self.scene, &m.name, base.as_deref());
            if self.apply("machine-layer", out) {
                self.run = None;
                self.status = match base {
                    Some(b) => format!("«{}» играет поверх «{b}»", m.name),
                    None => format!("«{}» снова играет сама по себе", m.name),
                };
            }
        }
    }
}
