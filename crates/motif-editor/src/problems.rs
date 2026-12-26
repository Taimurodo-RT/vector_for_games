//! «Проблемы»: everything wrong with the file in one list — script errors first, then what the
//! game or the ReyVec engine would get wrong (the warnings of «Для игры»). A click leads to the
//! line of the script or to the board, so a problem is fixed where it is.

use crate::app::App;
use crate::theme::{self, ACCENT, DANGER, FAINT, FG};
use egui::RichText;

/// How bad a problem is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Level {
    /// The script does not read: the scene shows the last version that did.
    Error,
    /// The scene works, but the game or an export will get something wrong.
    Warning,
}

/// Where a click on a problem leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Go {
    /// A byte offset in the script, with its 1-based line.
    Script { line: usize, offset: usize },
    /// A board of the file, by its place.
    Board(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Problem {
    pub level: Level,
    /// Where it is, in words: «строка 12» or the board's name.
    pub place: String,
    pub text: String,
    pub go: Option<Go>,
}

impl App {
    /// Every problem of the file, errors first.
    pub(crate) fn problems(&self) -> Vec<Problem> {
        let mut out: Vec<Problem> = self
            .errors
            .iter()
            .map(|e| Problem {
                level: Level::Error,
                place: format!("строка {}", e.line),
                text: e.message.clone(),
                go: Some(Go::Script { line: e.line, offset: e.offset }),
            })
            .collect();
        let docs = self.game_docs();
        for (board, text) in crate::game_panel::warnings(&docs, self.link.profile.as_ref()) {
            let go = docs.iter().position(|d| d.artboard.name == board).map(Go::Board);
            out.push(Problem { level: Level::Warning, place: board, text, go });
        }
        out
    }

    /// Follows a problem: the script opens at its line, or the board becomes the open one.
    pub(crate) fn go_to_problem(&mut self, go: &Go) {
        match *go {
            Go::Script { offset, .. } => {
                self.panels.set(crate::workspace::Panel::Script, true);
                let offset = offset.min(self.src.len());
                self.script_jump = Some(self.src[..offset].chars().count());
            }
            Go::Board(k) => self.switch_board(k),
        }
    }

    pub(crate) fn problems_window(&mut self, ctx: &egui::Context) {
        if !self.show_problems {
            return;
        }
        let problems = self.problems();
        let mut open = true;
        let mut go = None;
        egui::Window::new("Проблемы").id(egui::Id::unique("problems-window")).open(&mut open).default_width(420.0).default_height(360.0).show(ctx, |ui| {
            if problems.is_empty() {
                ui.label(RichText::new("Проблем нет: скрипт читается, игре и ReyVec всё понятно.").size(12.5).color(FG));
                return;
            }
            ui.label(RichText::new("Щелчок ведёт к строке скрипта или к холсту. Список обновляется сам.").size(11.5).color(FAINT));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                for p in &problems {
                    let (mark, color) = match p.level {
                        Level::Error => ("Ошибка", DANGER),
                        Level::Warning => ("Внимание", ACCENT),
                    };
                    let text = RichText::new(format!("{mark} · {}: {}", p.place, p.text)).size(12.0).color(color);
                    let resp = ui.add(egui::Label::new(text).wrap().sense(egui::Sense::click()));
                    if p.go.is_some() && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        go = p.go.clone();
                    }
                    ui.add_space(2.0);
                }
            });
        });
        self.show_problems = open;
        if let Some(go) = go {
            self.go_to_problem(&go);
        }
    }

    /// The top-bar button: how many problems there are, red while the script does not read.
    pub(crate) fn problems_button(&mut self, ui: &mut egui::Ui) {
        let n = self.problems().len();
        if n == 0 && !self.show_problems {
            return;
        }
        let kind = if self.show_problems { theme::ButtonKind::On } else { theme::ButtonKind::Normal };
        let label = if self.errors.is_empty() { format!("Проблемы {n}") } else { format!("Ошибки {n}") };
        if theme::button(ui, &label, kind).on_hover_text("Ошибки скрипта и всё, что игра или ReyVec поймут не так (F8)").clicked()
        {
            self.show_problems = !self.show_problems;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::editing_tests::fixture;

    #[test]
    fn a_script_error_leads_to_its_line_and_a_warning_to_its_board() {
        let mut app =
            fixture("artboard \"A\" 100x100\nrect a size 10\nanim Idle 1s {\n  a.x 0: 0 | 1: 10\n}\nmachine M {\n  input unused 0\n  state Idle\n}\n");
        let problems = app.problems();
        let warning = problems.iter().find(|p| p.text.contains("unused")).expect("the unread input is a problem");
        assert_eq!((warning.level, warning.place.as_str(), warning.go.clone()), (Level::Warning, "A", Some(Go::Board(0))));

        app.src = "artboard \"A\" 100x100\nrect a size 10\nrect b sise 10\n".into();
        app.reparse();
        let error = app.problems().into_iter().next().expect("the typo is a problem");
        assert_eq!((error.level, error.place.as_str()), (Level::Error, "строка 3"));
        app.panels.set(crate::workspace::Panel::Script, false);
        app.go_to_problem(error.go.as_ref().unwrap());
        assert!(app.panels.layout().shown(crate::workspace::Panel::Script));
        let at = app.script_jump.expect("the script is told where to put the cursor");
        assert_eq!(app.src.chars().take(at).filter(|&c| c == '\n').count() + 1, 3, "the cursor lands on line 3");
    }
}
