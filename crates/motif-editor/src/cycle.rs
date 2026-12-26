//! «Замкнуть цикл»: у повторяющейся анимации последний кадр должен совпадать с первым, иначе
//! на стыке поза прыгает. Каждая дорожка, начинающаяся ключом в 0, получает в конце клипа
//! ключ с тем же значением. Дорожки, которые уже замкнуты или начинаются позже 0, не трогаются.

use crate::app::App;
use motif_core::{Animation, Prop, Value};
use motif_script::set_key;

/// Ключи ближе этого (в секундах) считаются стоящими в одном времени.
const SAME_TIME: f64 = 0.005;

/// Какие ключи поставить в конце `anim`, чтобы он кончался позой начала.
pub(crate) fn loop_keys(anim: &Animation) -> Vec<(String, Prop, Value)> {
    anim.tracks
        .iter()
        .filter_map(|t| {
            let first = t.keys.first().filter(|k| k.time <= SAME_TIME)?;
            let last = t.keys.last()?;
            let closed = (last.time - anim.duration).abs() <= SAME_TIME && last.value == first.value;
            (!closed && t.keys.len() > 1).then(|| (t.node.clone(), t.prop, first.value))
        })
        .collect()
}

impl App {
    /// Ставит в конце клипа `name` ключи позы начала одним действием.
    pub(crate) fn close_loop(&mut self, name: &str) {
        if !self.can_edit() {
            return;
        }
        let Some(anim) = self.scene.doc.animations.iter().find(|a| a.name == name).cloned() else { return };
        let keys = loop_keys(&anim);
        if keys.is_empty() {
            self.status = format!("«{name}» уже кончается позой начала");
            return;
        }
        let mut source = self.src.clone();
        for (node, prop, value) in &keys {
            let Ok(scene) = motif_script::parse_in(&source, self.path.as_ref().and_then(|p| p.parent())) else { return };
            let Some(next) = set_key(&source, &scene, name, node, *prop, anim.duration, *value) else { return };
            source = next;
        }
        if self.apply_once("close-loop", Some(source)) {
            self.status = format!("«{name}» замкнут: {} дорожек кончаются позой начала", keys.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_open_tracks_that_start_at_zero_get_an_end_key() {
        let d = motif_script::parse(concat!(
            "artboard \"A\" 100x100\nrect a size 10 10\n",
            "anim Go 1s loop {\n",
            "  a.x 0: 0 | 0.5: 40\n",         // open: ends early
            "  a.y 0: 5 | 1: 9\n",            // open: ends on another value
            "  a.rot 0: 3 | 0.4: 9 | 1: 3\n", // closed
            "  a.opacity 0.2: 1 | 1: 0\n",    // starts later: left alone
            "  a.w 0: 10\n",                  // one key: nothing moves
            "}\n",
        ))
        .unwrap()
        .doc;
        let keys = loop_keys(&d.animations[0]);
        assert_eq!(keys, [("a".to_string(), Prop::X, Value::Num(0.0)), ("a".to_string(), Prop::Y, Value::Num(5.0))]);
    }
}
