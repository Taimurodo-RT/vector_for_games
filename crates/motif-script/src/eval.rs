//! Expands the statement tree into a `Document` and records where each property value came from.

use crate::parser::{MachineLine, MachineLineAst, NodeAst, ParamAst, Stmt, UseAst, ValueAst, ValueKind};
use crate::repeat::{RepeatKind, RepeatSite, Vary, VaryFill};
use crate::{AnimSite, Backdrop, EventSite, Instance, KeySite, MachineSite, NodeSite, ParamSite, Scene, ScriptError, Source, Span, SymbolSite, TrackSite};
use motif_core::kurbo::{Affine, Shape, Vec2};
use motif_core::{Animation, Artboard, Color, Document, Ease, Keyframe, Node, Prop, ShapeKind, Track, Value};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
enum Var {
    Num(f64),
    Color(Color),
    /// A color of the palette: a `let` of the top level, while nothing nearer has its name.
    Swatch(Color),
}

pub struct Evaluator<'a> {
    src: &'a str,
    /// Where the lines of the script end, so the line of a node is found without reading the
    /// script from its start for every node.
    line_ends: Vec<usize>,
    /// Folder that font files named in the script are relative to.
    base: Option<std::path::PathBuf>,
    vars: HashMap<String, Var>,
    /// `symbol` blocks by name: their parameters and objects.
    symbols: HashMap<String, (bool, Vec<ParamAst>, Vec<Stmt>)>,
    /// `style` lines by name: the properties each gives to the objects that take it.
    styles: HashMap<String, Vec<crate::parser::PropAst>>,
    /// Styles whose mistakes are already told: a style taken by ten objects is wrong once.
    styles_told: std::collections::HashSet<String>,
    /// Symbols whose variants are already read once: a wrong value of a variant is told once,
    /// however many copies the symbol has.
    variants_told: std::collections::HashSet<String>,
    /// Objects named by `hide` that a symbol does not have, already told, by where each is written.
    hide_told: std::collections::HashSet<usize>,
    /// The next lines read are the lines of a symbol itself, where its `variant` lines are.
    symbol_top: bool,
    /// Where the `style card` properties noted so far start: a line in a loop is noted once.
    style_uses_seen: std::collections::HashSet<usize>,
    /// Gradients of the palette by name, each with the palette names of its colors.
    gradients: HashMap<String, (motif_core::Gradient, Vec<Option<String>>)>,
    /// Where the colors and gradients noted so far start: a line in a loop is noted once.
    paint_seen: std::collections::HashSet<usize>,
    /// The theme the scene is read in (`theme dark { … }`): its values stand in for the values
    /// of the palette and of the styles. `None` reads the scene as it is written.
    pub theme: Option<String>,
    /// The copy whose symbol is being edited: the lines of the symbol are read for it as lines
    /// written by hand, so that an edit of its objects changes the symbol.
    pub editing: Option<String>,
    /// The seed a game gives to what varies: added to every `vary-seed` ([`crate::Reading::vary_seed`]).
    pub vary_seed: u32,
    /// The lines of that theme.
    theme_entries: Vec<crate::parser::ThemeEntryAst>,
    /// The lines of the theme that found the name they change, by their place in `theme_entries`.
    theme_used: std::collections::HashSet<usize>,
    /// Put before every id while a symbol is being copied: `coin1-`.
    prefix: String,
    /// How many symbols are being copied one inside another (to stop a symbol using itself).
    depth: usize,
    /// Ids named by `ik` and `skin`, checked once every object exists: node, id, where it is written.
    rig_refs: Vec<(usize, String, Span)>,
    /// Balls named by `on`, checked once every object exists.
    ball_refs: Vec<(usize, String, Span)>,
    /// Nodes with `part`, checked against the piece they belong to once the scene is built.
    part_refs: Vec<(usize, Span)>,
    /// Pieces with `ui`, checked for the parts their kind cannot do without.
    role_refs: Vec<(usize, Span)>,
    /// Objects named by `tie` (any object) and ropes named by `hang` and `links` (`true`).
    rope_refs: Vec<(usize, String, Span, bool)>,
    morph_refs: Vec<(usize, String, Span)>,
    /// Shapes with `match`: each mark with the span of its group, checked against the key contours.
    match_refs: Vec<(usize, Vec<Span>)>,
    /// Groups that repeat along an outline, placed once every object exists: the id of the
    /// group, the id of the outline as written, the prefix it was written under, where.
    along_refs: Vec<(String, String, String, Span)>,
    pub scene: Scene,
    pub errors: Vec<ScriptError>,
}

impl<'a> Evaluator<'a> {
    pub fn new(src: &'a str, base: Option<&std::path::Path>) -> Self {
        Evaluator {
            src,
            line_ends: src.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i).collect(),
            base: base.map(|b| b.to_path_buf()),
            vars: HashMap::new(),
            symbols: HashMap::new(),
            styles: HashMap::new(),
            styles_told: Default::default(),
            variants_told: Default::default(),
            hide_told: Default::default(),
            symbol_top: false,
            style_uses_seen: Default::default(),
            gradients: HashMap::new(),
            paint_seen: Default::default(),
            theme: None,
            editing: None,
            vary_seed: 0,
            theme_entries: Vec::new(),
            theme_used: Default::default(),
            prefix: String::new(),
            depth: 0,
            rig_refs: Vec::new(),
            ball_refs: Vec::new(),
            part_refs: Vec::new(),
            role_refs: Vec::new(),
            rope_refs: Vec::new(),
            morph_refs: Vec::new(),
            match_refs: Vec::new(),
            along_refs: Vec::new(),
            scene: Scene {
                doc: Document::new(Artboard::default()),
                sources: HashMap::new(),
                sites: HashMap::new(),
                override_close: None,
                anims: HashMap::new(),
                parameter_values: HashMap::new(),
                driver_sites: HashMap::new(),
                corrective_sites: HashMap::new(),
                blocks_start: None,
                override_entries: Vec::new(),
                own_texts: HashMap::new(),
                path_sources: HashMap::new(),
                prop_spans: HashMap::new(),
                backdrop: None,
                guides: Vec::new(),
                symbols: Vec::new(),
                instances: HashMap::new(),
                machines: HashMap::new(),
                world: None,
                directions: None,
                directions_turn: Vec::new(),
                weights: HashMap::new(),
                board_cell: None,
                board_tags: None,
                palette: Vec::new(),
                refs: HashMap::new(),
                gradient_refs: HashMap::new(),
                styles: Vec::new(),
                style_uses: Vec::new(),
                styled: HashMap::new(),
                gradients: Vec::new(),
                gradient_names: HashMap::new(),
                colors: Vec::new(),
                gradient_sites: Vec::new(),
                themes: Vec::new(),
                theme: None,
                editing: None,
                repeats: HashMap::new(),
                includes: Vec::new(),
            },
            errors: Vec::new(),
        }
    }

    /// The `include` lines of the script. The places of colors, gradients and styles inside
    /// what they give are not noted: all of them are the place of the line.
    pub fn include(&mut self, includes: &[crate::IncludeSite]) {
        self.scene.includes = includes.to_vec();
        for i in includes {
            self.paint_seen.insert(i.span.start);
            self.style_uses_seen.insert(i.span.start);
            for file in &i.files {
                let from_scene = self.base.as_deref().and_then(|b| file.strip_prefix(b).ok()).unwrap_or(file);
                let name = from_scene.to_string_lossy().replace('\\', "/");
                if !self.scene.doc.includes.contains(&name) {
                    self.scene.doc.includes.push(name);
                }
            }
        }
    }

    fn err(&mut self, span: Span, msg: impl Into<String>) {
        let msg = match self.scene.included(span) {
            // The file tells its own mistakes itself, and the scene told that at the line.
            Some(site) if site.broken => return,
            Some(site) => format!("в подключённом файле «{}»: {}", site.path, msg.into()),
            None => msg.into(),
        };
        self.errors.push(ScriptError::at(self.src, span.start, msg));
    }

    /// Reads what [`Evaluator::run`] had no reason to read: what a style holds and no object
    /// takes, and a symbol that is never placed. Only the places of their colors, gradients and
    /// styles are kept, so that an edit of the whole scene (a color replaced everywhere, a name
    /// changed) reaches them too. Nothing they make stays, and their mistakes stay untold until
    /// they are used.
    pub fn read_unused(&mut self) {
        let errors = self.errors.len();
        let styles: Vec<Vec<crate::parser::PropAst>> = self.scene.styles.iter().filter_map(|s| self.styles.get(&s.name).cloned()).collect();
        for p in styles.iter().flatten() {
            if matches!(p.key.as_str(), "gradient" | "stroke-gradient") {
                let span = Span::new(p.values[0].span.start, p.values[p.values.len() - 1].span.end);
                let found = match &p.values[..] {
                    [ValueAst { kind: ValueKind::Ref(name), .. }] if name != "linear" && name != "radial" => {
                        self.gradients.get(name).map(|(g, _)| (g.clone(), Some(name.clone())))
                    }
                    _ => self.gradient_of(&p.values, p.key_span, &p.key).map(|(g, _)| (g, None)),
                };
                if let Some((gradient, name)) = found
                    && self.paint_seen.insert(span.start)
                {
                    self.scene.gradient_sites.push(crate::GradientSite { span, gradient, name });
                }
                continue;
            }
            for v in &p.values {
                match &v.kind {
                    ValueKind::Color(c) => self.note_color(v.span, *c, None),
                    ValueKind::Ref(name) => {
                        if let Some(Var::Swatch(c)) = self.vars.get(name).copied() {
                            self.note_color(v.span, c, Some(name));
                        }
                    }
                    _ => {}
                }
            }
        }
        self.errors.truncate(errors);

        let placed: std::collections::HashSet<&str> = self.scene.instances.values().map(|i| i.symbol.as_str()).collect();
        let symbols: Vec<String> = self.scene.symbols.iter().filter(|s| !placed.contains(s.name.as_str())).map(|s| s.name.clone()).collect();
        if symbols.is_empty() {
            return;
        }
        let (scene, vars) = (self.scene.clone(), self.vars.clone());
        self.depth += 1;
        for name in symbols {
            let Some((_, params, body)) = self.symbols.get(&name).cloned() else { continue };
            for p in &params {
                match self.param_value(&p.value) {
                    Some(Value::Num(n)) => self.vars.insert(p.name.clone(), Var::Num(n)),
                    Some(Value::Color(c)) => self.vars.insert(p.name.clone(), Var::Color(c)),
                    _ => None,
                };
            }
            // The values of its variants hold colors too.
            for s in &body {
                if let Stmt::Variant { values, .. } = s {
                    for p in values {
                        self.param_value(&p.value);
                    }
                }
            }
            self.prefix = format!("unused-{name}-");
            self.symbol_top = true;
            self.stmts(&body, None, true);
            self.symbol_top = false;
            self.vars.clone_from(&vars);
        }
        let found = (std::mem::take(&mut self.scene.colors), std::mem::take(&mut self.scene.gradient_sites), std::mem::take(&mut self.scene.style_uses));
        self.scene = scene;
        (self.scene.colors, self.scene.gradient_sites, self.scene.style_uses) = found;
        self.errors.truncate(errors);
        self.prefix.clear();
        self.depth -= 1;
    }

    /// The line of the theme being read that changes `name` (a style, or a name of the
    /// palette), marked as having found it.
    fn theme_entry(&mut self, name: &str, style: bool) -> Option<crate::parser::ThemeEntryAst> {
        let at = self.theme_entries.iter().position(|e| e.name == name && matches!(e.value, crate::parser::ThemeValueAst::Style { .. }) == style)?;
        self.theme_used.insert(at);
        Some(self.theme_entries[at].clone())
    }

    pub fn run(&mut self, stmts: &[Stmt]) {
        // Themes first: a theme may be written above or below the names it changes.
        let mut written: std::collections::HashSet<(&str, &str, bool)> = Default::default();
        for s in stmts {
            if let Stmt::Theme { name, name_span, entries, span, close } = s {
                let mut site = crate::ThemeSite { name: name.clone(), name_span: *name_span, span: *span, close: *close, entries: Vec::new() };
                for e in entries {
                    let style = matches!(e.value, crate::parser::ThemeValueAst::Style { .. });
                    if !written.insert((name, &e.name, style)) {
                        let what = if style { "стиль" } else { "имя" };
                        self.err(e.name_span, format!("в теме «{name}» {what} «{}» уже записано", e.name));
                        continue;
                    }
                    site.entries.push(crate::ThemeEntrySite { name: e.name.clone(), name_span: e.name_span, span: e.span, style });
                    if self.theme.as_deref() == Some(name) {
                        self.theme_entries.push(e.clone());
                    }
                }
                self.scene.themes.push(site);
                if !self.scene.doc.themes.contains(name) {
                    self.scene.doc.themes.push(name.clone());
                }
            }
        }
        // A theme the scene does not have changes nothing.
        self.theme = self.theme.take().filter(|t| self.scene.doc.themes.contains(t));
        self.scene.theme.clone_from(&self.theme);
        // Symbols can be used above the place they are written.
        for s in stmts {
            if let Stmt::Symbol { name, name_span, clip, params, body, span } = s {
                if self.symbols.contains_key(name) {
                    self.err(*name_span, format!("символ «{name}» уже есть"));
                    continue;
                }
                let mut defaults = Vec::new();
                for p in params {
                    if defaults.iter().any(|(n, _)| n == &p.name) {
                        self.err(p.name_span, format!("параметр «{}» уже есть", p.name));
                    }
                    if let Some(v) = self.param_value(&p.value) {
                        defaults.push((p.name.clone(), v));
                    }
                    // A default is read before any `let`, so it cannot be a palette name: the
                    // color is made here, like after `let`.
                    if let Some(site) = self.scene.colors.last_mut().filter(|s| s.span == p.value.span) {
                        site.decl = true;
                    }
                }
                let mut variants: Vec<crate::VariantSite> = Vec::new();
                for v in body {
                    let Stmt::Variant { name: variant, name_span, values, hide, show, span } = v else { continue };
                    if variants.iter().any(|w| &w.name == variant) {
                        self.err(*name_span, format!("у символа «{name}» уже есть вариант «{variant}»"));
                        continue;
                    }
                    for (k, p) in values.iter().enumerate() {
                        if !params.iter().any(|q| q.name == p.name) {
                            let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
                            let hint = if names.is_empty() {
                                "у него нет параметров".to_string()
                            } else {
                                format!("есть: {}", names.join(", "))
                            };
                            self.err(p.name_span, format!("у символа «{name}» нет параметра «{}»: {hint}", p.name));
                        } else if values[..k].iter().any(|q| q.name == p.name) {
                            self.err(p.name_span, format!("параметр «{}» в варианте «{variant}» уже задан", p.name));
                        }
                    }
                    for (part, part_span) in show {
                        if hide.iter().any(|(h, _)| h == part) {
                            self.err(*part_span, format!("вариант «{variant}» и скрывает, и показывает «{part}»: оставьте одно"));
                        }
                    }
                    variants.push(crate::VariantSite {
                        name: variant.clone(),
                        name_span: *name_span,
                        span: *span,
                        values: values.iter().map(|p| crate::VariantValue { name: p.name.clone(), span: p.value.span, value: None }).collect(),
                        hide: hide.clone(),
                        show: show.clone(),
                    });
                }
                let mut tags: Vec<String> = Vec::new();
                let mut tags_span = None;
                for t in body {
                    let Stmt::Tags { tags: words, span } = t else { continue };
                    if tags_span.is_some() {
                        self.err(*span, format!("у символа «{name}» уже есть строка tags: все слова пишутся в одной"));
                        continue;
                    }
                    tags_span = Some(*span);
                    for (w, _) in words {
                        if !tags.iter().any(|t| t.to_lowercase() == w.to_lowercase()) {
                            tags.push(w.clone());
                        }
                    }
                }
                self.symbols.insert(name.clone(), (*clip, params.clone(), body.clone()));
                self.scene.symbols.push(SymbolSite {
                    name: name.clone(),
                    clip: *clip,
                    params: defaults,
                    span: *span,
                    variants,
                    hidden: hidden_parts(body),
                    tags,
                    tags_span,
                });
            }
        }
        // Styles too: an object may take a style written below it.
        for s in stmts {
            if let Stmt::Style { name, name_span, props, insert_at, span } = s {
                if self.styles.contains_key(name) {
                    self.err(*name_span, format!("стиль «{name}» уже есть"));
                    continue;
                }
                // The theme's line of the style stands in for the whole line.
                let themed = self.theme_entry(name, true);
                let (decl, decl_name) = (*span, *name_span);
                let (props, name_span, span, insert_at) = match &themed {
                    Some(crate::parser::ThemeEntryAst { name_span, span, value: crate::parser::ThemeValueAst::Style { props, insert_at }, .. }) => {
                        (props, name_span, span, insert_at)
                    }
                    _ => (props, name_span, span, insert_at),
                };
                self.styles.insert(name.clone(), props.clone());
                self.scene.styles.push(crate::StyleSite {
                    name: name.clone(),
                    name_span: *name_span,
                    span: *span,
                    insert_at: *insert_at,
                    props: props.iter().map(|p| (p.key.clone(), Span::new(p.key_span.start, p.values.last().map_or(p.key_span.end, |v| v.span.end)))).collect(),
                    themed: themed.is_some(),
                    decl,
                    decl_name,
                });
            }
        }
        // Animations and overrides refer to nodes, so they run after the whole tree is built.
        self.stmts(stmts, None, false);
        // A line of the theme that changes nothing is a mistyped name.
        let theme = self.theme.clone().unwrap_or_default();
        for (at, e) in self.theme_entries.clone().into_iter().enumerate() {
            if self.theme_used.contains(&at) {
                continue;
            }
            let list = |names: Vec<&str>| if names.is_empty() { "их пока нет".to_string() } else { names.join(", ") };
            let message = if matches!(e.value, crate::parser::ThemeValueAst::Style { .. }) {
                let known = list(self.scene.styles.iter().map(|s| s.name.as_str()).collect());
                format!("тема «{theme}» меняет стиль «{}», а такого стиля нет. Стили сцены: {known}", e.name)
            } else {
                let mut names: Vec<&str> =
                    self.scene.palette.iter().map(|s| s.name.as_str()).chain(self.scene.gradients.iter().map(|s| s.name.as_str())).collect();
                names.dedup();
                let known = list(names);
                format!("тема «{theme}» меняет «{}», а такого имени на верхнем уровне сцены нет (let {} = …). Палитра: {known}", e.name, e.name)
            };
            self.err(e.name_span, message);
        }
        for s in stmts {
            if let Stmt::Override { entries, close, start } = s {
                self.note_block(*start);
                self.scene.override_close = Some(*close);
                for e in entries {
                    if e.prop == "content" {
                        self.own_text(e);
                        continue;
                    }
                    let Some(prop) = self.prop_path(&e.prop, e.span) else { continue };
                    let Some(index) = self.scene.doc.index_of(&e.node) else {
                        self.err(e.span, format!("нет объекта «{}»", e.node));
                        continue;
                    };
                    self.scene.override_entries.push((e.node.clone(), Span::new(e.span.start, e.value.span.end)));
                    // While a symbol is edited through a copy, the copy shows the symbol itself:
                    // what the copy changes for itself waits in the script.
                    if crate::symbol::edited_part(&self.scene, &e.node).is_some() {
                        continue;
                    }
                    let Some(value) = self.value(&e.value) else { continue };
                    self.scene.doc.nodes[index].set(prop, value);
                    self.scene
                        .sources
                        .insert((e.node.clone(), prop), Source { span: e.value.span, editable: e.value.is_literal(), paired: None, from_override: true });
                }
            }
        }
        self.place_along();
        self.check_rig();
        self.check_combines();
        for s in stmts {
            if let Stmt::Directions { count, turn, mirror, span } = s {
                self.directions(count, turn, *mirror, *span);
            }
        }
        for s in stmts {
            if let Stmt::Weights { node, node_span, strokes, span, close } = s {
                self.note_block(span.start);
                self.weights(node, *node_span, strokes, *span, *close);
            }
        }
        // The setup pose is the one skinned shapes were drawn in.
        self.errors.extend(crate::parameters::evaluate(self.src, &mut self.scene, stmts));
        self.errors.extend(crate::correctives::evaluate(self.src, &mut self.scene, stmts));
        self.scene.doc.apply_parameters();
        self.scene.doc.bind_skins();
        self.scene.doc.rig();
        for s in stmts {
            if let Stmt::Anim { name, duration, looping, tracks, events, span, close, duration_span, loop_span, uid } = s {
                self.note_block(span.start);
                if self.scene.doc.animation(name).is_some() {
                    self.err(*span, format!("анимация «{name}» уже есть"));
                    continue;
                }
                if let Err((span, msg)) = give_id(&mut self.scene.doc.ids, motif_core::IdKind::Animation, "", name, uid) {
                    self.err(span, msg);
                }
                let mut anim = Animation { name: name.clone(), duration: *duration, looping: *looping, tracks: Vec::new(), events: Vec::new() };
                let mut site = AnimSite { close: *close, duration: *duration_span, loop_word: *loop_span, tracks: Vec::new(), events: Vec::new() };
                for e in events {
                    if site.events.iter().any(|s| s.name == e.name) {
                        self.err(e.name_span, format!("событие «{}» уже есть в этой анимации: допишите время в ту же строку", e.name));
                        continue;
                    }
                    if let Err((span, msg)) = give_id(&mut self.scene.doc.ids, motif_core::IdKind::Event, "", &e.name, &e.uid) {
                        self.err(span, msg);
                    }
                    for &(t, span) in &e.times {
                        if t < 0.0 || t > *duration + 1e-9 {
                            self.err(span, format!("время события вне анимации: от 0 до {}", crate::fmt_num(*duration)));
                        } else {
                            anim.events.push(motif_core::AnimEvent {
                                name: e.name.clone(),
                                time: t,
                                data: e.data.iter().map(|(k, v, _)| (k.clone(), v.clone())).collect(),
                            });
                        }
                    }
                    site.events.push(EventSite { name: e.name.clone(), span: e.span, times: e.times.clone(), data: e.data_span });
                }
                anim.events.sort_by(|a, b| a.time.total_cmp(&b.time));
                for t in tracks {
                    let world = t.node == "world" && self.scene.doc.index_of(&t.node).is_none();
                    let parameter = self.scene.doc.parameter(&t.node).cloned();
                    if !world && parameter.is_none() && self.scene.doc.index_of(&t.node).is_none() {
                        self.err(t.span, format!("нет объекта «{}»", t.node));
                        continue;
                    }
                    let Some(prop) = self.prop_path(&t.prop, t.span) else { continue };
                    if parameter.is_some() != (prop == Prop::Parameter) {
                        self.err(t.span, "параметр движения анимируется дорожкой имя.value; у фигуры свойства value нет");
                        continue;
                    }
                    if world != prop.is_world() {
                        let msg = if world {
                            "у мира ключи gravity-x, gravity-y, wind-x, wind-y и gust: world.wind-x 0: 0 | 2: 300".to_string()
                        } else {
                            format!("«{}» — свойство мира: world.{}", t.prop, t.prop)
                        };
                        self.err(t.span, msg);
                        continue;
                    }
                    if matches!(prop, Prop::WarpX(_) | Prop::WarpY(_)) && self.scene.doc.node(&t.node).is_none_or(|n| n.lattice.is_none()) {
                        self.err(t.span, "ключ warp требует сетки deform");
                        continue;
                    }
                    if prop == Prop::Contour && self.scene.doc.node(&t.node).is_none_or(|n| n.forms.is_none()) {
                        self.err(t.span, "ключ contour требует forms");
                        continue;
                    }
                    let mut keys = Vec::new();
                    for k in &t.keys {
                        let ease = k.ease.unwrap_or(Ease::EaseInOut);
                        if let Some(value) = self.value(&k.value) {
                            if let Some(p) = &parameter
                                && !matches!(value, Value::Num(v) if v.is_finite() && v >= p.min && v <= p.max)
                            {
                                self.err(k.value.span, format!("ключ параметра должен быть числом от {} до {}", p.min, p.max));
                                continue;
                            }
                            if prop == Prop::Contour
                                && !matches!(value,Value::Num(v) if v.is_finite() && v>=0.0 && v.fract()==0.0 && v<=self.scene.doc.node(&t.node).and_then(|n|n.forms.as_ref()).map_or(0,|f|f.shapes.len()) as f64)
                            {
                                self.err(k.value.span, "ключ contour — целый индекс существующей формы, 0 — исходник");
                                continue;
                            }
                            if matches!(prop, Prop::WarpX(_) | Prop::WarpY(_) | Prop::Visible)
                                && !matches!(value,Value::Num(v) if v.is_finite() && v.abs()<=1e6)
                            {
                                self.err(k.value.span, "ключ должен быть конечным числом");
                                continue;
                            }
                            keys.push(Keyframe { time: k.time, value, ease });
                        }
                    }
                    keys.sort_by(|a, b| a.time.total_cmp(&b.time));
                    anim.tracks.push(Track { node: t.node.clone(), prop, keys });
                    let keys: Vec<KeySite> =
                        t.keys.iter().map(|k| KeySite { time: k.time, span: k.span, value: k.value.span, time_span: k.time_span, ease: k.ease_span }).collect();
                    let end = keys.last().map_or(t.span.end, |k| k.span.end);
                    site.tracks.push(TrackSite { node: t.node.clone(), prop, span: Span::new(t.span.start, end), keys });
                }
                self.scene.doc.animations.push(anim);
                self.scene.anims.insert(name.clone(), site);
            }
        }
        self.check_roles();
        // Machines play animations, so they come last.
        let mut layers: Vec<(String, String, Span)> = Vec::new();
        for s in stmts {
            if let Stmt::Machine { name, name_span, layer, lines, span, close } = s {
                self.note_block(span.start);
                if self.scene.doc.machine(name).is_some() {
                    self.err(*name_span, format!("машина «{name}» уже есть"));
                    continue;
                }
                self.machine(name, lines, *span, *close);
                if let Some((base, base_span)) = layer {
                    layers.push((name.clone(), base.clone(), *base_span));
                }
            }
        }
        // A layer plays on top of a machine that is not a layer itself, so stacks stay one deep.
        let tops: Vec<String> = self.scene.doc.machines.iter().map(|m| m.name.clone()).collect();
        for (name, base, span) in layers {
            if base == name {
                self.err(span, "машина не может быть слоем самой себя");
            } else if !tops.contains(&base) {
                self.err(span, format!("нет машины «{base}»"));
            } else if let Some(m) = self.scene.doc.machines.iter_mut().find(|m| m.name == name) {
                m.layer = Some(base);
            }
        }
        let doc = &self.scene.doc;
        let nested: Vec<String> = doc
            .machines
            .iter()
            .filter(|m| m.layer.as_ref().is_some_and(|b| doc.machine(b).is_some_and(|b| b.layer.is_some())))
            .map(|m| m.name.clone())
            .collect();
        // Cleared, so two layers on each other never play each other round in circles.
        for name in nested {
            let span = self.scene.machines.get(&name).map_or(Span::new(0, 0), |s| s.span);
            self.err(span, format!("«{name}» — слой поверх другого слоя: кладите слои прямо на основную машину"));
            if let Some(m) = self.scene.doc.machines.iter_mut().find(|m| m.name == name) {
                m.layer = None;
            }
        }
    }

    /// Every `ui` control has the parts it cannot do without. After the animations: a slider
    /// its Value animation draws needs none.
    fn check_roles(&mut self) {
        let doc = &self.scene.doc;
        let mut errors = Vec::new();
        for (i, span) in std::mem::take(&mut self.role_refs) {
            let role = doc.nodes[i].ui_role;
            // A dial is drawn by its Value animation: it needs no track or grabber.
            if motif_core::is_dial(doc, i) {
                continue;
            }
            let missing: Vec<_> = role
                .required()
                .iter()
                .filter(|want| !doc.nodes.iter().enumerate().any(|(k, n)| n.part == Some(**want) && ui_owner(doc, k) == Some(i)))
                .map(|p| format!("part {}", p.keyword()))
                .collect();
            if !missing.is_empty() {
                errors.push((span, format!("для ui {} внутри не хватает: {}", role.keyword(), missing.join(", "))));
            }
        }
        for (i, spans) in std::mem::take(&mut self.match_refs) {
            let keys = doc.key_contours(i);
            for (k, msg) in motif_core::check_links(&keys, &doc.nodes[i].morph_links) {
                errors.push((spans[k], msg));
            }
        }
        for (span, msg) in errors {
            self.err(span, msg);
        }
    }

    fn directions(&mut self, count: &ValueAst, turn: &[(String, Span)], mirror: bool, span: Span) {
        if self.scene.directions.is_some() {
            self.err(span, "directions одна строка на холст");
            return;
        }
        self.scene.directions = Some(span);
        self.scene.directions_turn = turn.to_vec();
        let count = match self.value(count) {
            Some(Value::Num(n)) if n == 4.0 || n == 8.0 => n as usize,
            _ => {
                self.err(count.span, "directions 4 или directions 8: сколько сторон снимать");
                return;
            }
        };
        for (id, at) in turn {
            if self.scene.doc.index_of(id).is_none() {
                self.err(*at, format!("нет объекта «{id}»"));
            }
        }
        let turn = turn.iter().map(|(id, _)| id.clone()).collect();
        self.scene.doc.directions = Some(motif_core::Directions { count, turn, mirror });
    }

    /// A live operation takes the outlines of its shapes as bones, morphs and keys leave them.
    /// An outline that a simulation computes, and a mask, cannot take part.
    fn check_combines(&mut self) {
        let doc = &self.scene.doc;
        let mut errors = Vec::new();
        for (g, group) in doc.nodes.iter().enumerate().filter(|(_, n)| n.combine.is_some()) {
            let at =
                |id: &str| self.scene.prop_spans.get(&(id.to_string(), "combine".to_string())).copied().or_else(|| self.scene.sites.get(id).map(|s| s.id_span));
            let Some(span) = at(&group.id) else { continue };
            if group.clip {
                errors.push((span, "у группы и combine, и clip: первый объект был бы и маской, и нижней фигурой операции. Оставьте что-то одно".to_string()));
            }
            for (_, n) in doc.nodes.iter().enumerate().skip(g + 1).take_while(|(i, _)| doc.is_inside(*i, g)) {
                let what = if n.soft.is_some() {
                    "мягкое тело"
                } else if n.rope.is_some() {
                    "верёвка или ткань"
                } else if n.fluid.is_some() {
                    "жидкость"
                } else if n.emit.is_some() {
                    "источник частиц"
                } else if n.body.is_some() {
                    "3D-тело"
                } else {
                    continue;
                };
                errors.push((span, format!("в операции combine не может быть «{}»: это {what}, его форму считает не контур. Вынесите объект из группы", n.id)));
            }
        }
        for (span, msg) in errors {
            self.err(span, msg);
        }
    }

    /// IK targets and skin bones must exist; a target must not hang from the chain it moves.
    fn check_rig(&mut self) {
        let refs = std::mem::take(&mut self.rig_refs);
        let doc = &self.scene.doc;
        let mut errors = Vec::new();
        for (i, id, span) in refs {
            let Some(t) = doc.index_of(&id) else {
                errors.push((span, format!("нет объекта «{id}»")));
                continue;
            };
            let node = &doc.nodes[i];
            match &node.ik {
                Some(ik) if ik.target == id => {
                    let mut root = i;
                    for _ in 1..ik.chain.max(1) {
                        match doc.nodes[root].parent {
                            Some(p) if doc.nodes[p].kind == ShapeKind::Bone => root = p,
                            _ => break,
                        }
                    }
                    let mut up = Some(t);
                    while let Some(k) = up {
                        if k == root {
                            errors.push((span, format!("цель «{id}» внутри цепочки костей, которую она двигает: вынесите её из костей")));
                            break;
                        }
                        up = doc.nodes[k].parent;
                    }
                }
                _ if doc.nodes[t].kind != ShapeKind::Bone => errors.push((span, format!("«{id}» — не кость: skin перечисляет кости"))),
                _ => {}
            }
        }
        for (i, id, span) in std::mem::take(&mut self.ball_refs) {
            match doc.index_of(&id) {
                None => errors.push((span, format!("нет объекта «{id}»"))),
                Some(b) if b == i => errors.push((span, "объект не может лежать на самом себе".to_string())),
                Some(b) if matches!(doc.nodes[b].kind, ShapeKind::Group | ShapeKind::Bone) => {
                    errors.push((span, format!("«{id}» — не фигура: шаром для on служит ellipse или другая фигура")))
                }
                Some(_) => {}
            }
        }
        for (i, id, span, rope) in std::mem::take(&mut self.rope_refs) {
            match doc.index_of(&id) {
                None => errors.push((span, format!("нет объекта «{id}»"))),
                Some(r) if r == i => errors.push((span, "объект не может держаться сам за себя".to_string())),
                Some(r) if rope && doc.nodes[r].rope.as_ref().is_none_or(|r| r.cloth) => {
                    errors.push((span, format!("«{id}» — не верёвка: сделайте её верёвкой, rope")))
                }
                Some(_) => {}
            }
        }
        for (i, span) in std::mem::take(&mut self.part_refs) {
            let part = doc.nodes[i].part.unwrap_or(motif_core::UiPart::Text);
            match ui_owner(doc, i) {
                None => errors.push((span, "part — деталь составного элемента: положите её в группу с ui, например ui progress".to_string())),
                Some(k) if !doc.nodes[k].ui_role.parts().contains(&part) => {
                    let role = doc.nodes[k].ui_role;
                    let allowed: Vec<_> = role.parts().iter().map(|p| p.keyword()).collect();
                    let name = if role.keyword().is_empty() { "ui".to_string() } else { format!("ui {}", role.keyword()) };
                    errors.push((
                        span,
                        if allowed.is_empty() {
                            format!("у «{name}» нет деталей part")
                        } else {
                            format!("у «{name}» детали: {}", allowed.join(", "))
                        },
                    ))
                }
                Some(_) if part == motif_core::UiPart::Text && doc.nodes[i].kind != ShapeKind::Text => {
                    errors.push((span, "part text — подпись: это должен быть text".to_string()))
                }
                Some(_) => {}
            }
        }
        for (i, id, span) in std::mem::take(&mut self.morph_refs) {
            match doc.index_of(&id) {
                None => errors.push((span, format!("нет объекта «{id}»"))),
                Some(t) if t == i => errors.push((span, "фигура не может перетекать сама в себя".to_string())),
                Some(t) if matches!(doc.nodes[t].kind, ShapeKind::Group | ShapeKind::Bone) => {
                    errors.push((span, format!("«{id}» — не фигура: морфинг перетекает в контур другой фигуры")))
                }
                Some(_) => {}
            }
        }
        for (span, msg) in errors {
            self.err(span, msg);
        }
    }

    fn machine(&mut self, name: &str, lines: &[MachineLineAst], span: Span, close: usize) {
        use motif_core::{Cond, CondOp, Input, InputKind, Listener, Machine, State, Transition};
        let mut m = Machine {
            name: name.to_string(),
            inputs: Vec::new(),
            listeners: Vec::new(),
            states: Vec::new(),
            transitions: Vec::new(),
            any_pos: None,
            layer: None,
        };
        let mut site = MachineSite { span, close, inputs: Vec::new(), listeners: Vec::new(), states: Vec::new(), transitions: Vec::new(), any: None };
        // Inputs and states first: transitions may name them before they are written.
        let mut blend_inputs: Vec<(String, Span)> = Vec::new();
        for l in lines {
            match &l.line {
                MachineLine::Input { name, name_span, kind, default, uid } => {
                    if m.input(name).is_some() {
                        self.err(*name_span, format!("вход «{name}» уже есть"));
                        continue;
                    }
                    if let Err((span, msg)) = give_id(&mut self.scene.doc.ids, motif_core::IdKind::Input, &m.name, name, uid) {
                        self.err(span, msg);
                    }
                    m.inputs.push(Input { name: name.clone(), kind: *kind, default: *default });
                    site.inputs.push(l.span);
                }
                MachineLine::State { name, name_span, anim, blend, at, uid } => {
                    if m.state(name).is_some() || name == "any" {
                        self.err(*name_span, format!("состояние «{name}» уже есть"));
                        continue;
                    }
                    if let Err((span, msg)) = give_id(&mut self.scene.doc.ids, motif_core::IdKind::State, &m.name, name, uid) {
                        self.err(span, msg);
                    }
                    if let Some(b) = blend {
                        if anim.is_some() {
                            self.err(*name_span, "у состояния либо anim, либо blend");
                            continue;
                        }
                        if let Some((a, span, _)) = b.points.iter().find(|(a, ..)| self.scene.doc.animation(a).is_none()) {
                            self.err(*span, format!("нет анимации «{a}»"));
                            continue;
                        }
                        let mut points: Vec<(String, f64)> = b.points.iter().map(|(a, _, v)| (a.clone(), *v)).collect();
                        points.sort_by(|x, y| x.1.total_cmp(&y.1));
                        if points.windows(2).any(|w| w[0].1 == w[1].1) {
                            self.err(b.input.1, "у двух анимаций смешивания одно значение: дайте им разные");
                            continue;
                        }
                        blend_inputs.push(b.input.clone());
                        let blend = motif_core::StateBlend { input: b.input.0.clone(), points };
                        m.states.push(State { name: name.clone(), anim: blend.points[0].0.clone(), pos: *at, blend: Some(blend) });
                        site.states.push(l.span);
                        continue;
                    }
                    let (anim, anim_span) = anim.clone().unwrap_or((name.clone(), *name_span));
                    if self.scene.doc.animation(&anim).is_none() {
                        let hint = if anim == *name { format!(": напишите state {name} anim ИмяАнимации") } else { String::new() };
                        self.err(anim_span, format!("нет анимации «{anim}»{hint}"));
                        continue;
                    }
                    m.states.push(State { name: name.clone(), anim, pos: *at, blend: None });
                    site.states.push(l.span);
                }
                MachineLine::AnyAt(x, y) => {
                    m.any_pos = Some((*x, *y));
                    site.any = Some(l.span);
                }
                MachineLine::Transition { .. } | MachineLine::Listen { .. } => {}
            }
        }
        // A blend state reads a number input, which may be written after it.
        for (input, span) in blend_inputs {
            match m.input(&input).map(|i| m.inputs[i].kind) {
                Some(InputKind::Number) => {}
                Some(_) => self.err(span, format!("смешивание читает число, а «{input}» — флаг: input {input} 0")),
                None => self.err(span, format!("нет входа «{input}»: добавьте строку input {input} 0")),
            }
        }
        for l in lines {
            let MachineLine::Listen { node, node_span, event, input, input_span } = &l.line else { continue };
            if self.scene.doc.node(node).is_none() {
                self.err(*node_span, format!("нет объекта «{node}»"));
                continue;
            }
            let Some(kind) = m.input(input).map(|i| m.inputs[i].kind) else {
                self.err(*input_span, format!("нет входа «{input}»: добавьте строку input {input} false"));
                continue;
            };
            if !event.fits(kind) {
                let want = match event {
                    motif_core::PointerEvent::X | motif_core::PointerEvent::Y => "числом: input имя 0",
                    _ => "флагом: input имя false",
                };
                self.err(*input_span, format!("«{}» ведёт вход {want}", event.keyword()));
                continue;
            }
            m.listeners.push(Listener { node: node.clone(), event: *event, input: input.clone() });
            site.listeners.push(l.span);
        }
        for l in lines {
            let MachineLine::Transition { from, from_span, to, to_span, conds, at_end, blend } = &l.line else { continue };
            let from = match from {
                None => None,
                Some(f) => match m.state(f) {
                    Some(i) => Some(i),
                    None => {
                        self.err(*from_span, format!("нет состояния «{f}»"));
                        continue;
                    }
                },
            };
            let Some(to) = m.state(to) else {
                self.err(*to_span, format!("нет состояния «{to}»"));
                continue;
            };
            let mut ok = true;
            let mut out = Vec::new();
            for c in conds {
                let Some(input) = m.input(&c.input).map(|i| &m.inputs[i]) else {
                    self.err(c.span, format!("нет входа «{}»: добавьте строку input {} false", c.input, c.input));
                    ok = false;
                    continue;
                };
                let bad = match (input.kind, c.op) {
                    (InputKind::Number, CondOp::Is | CondOp::Not) => Some(format!("«{}» — число: сравните его, например {} > 0", c.input, c.input)),
                    (InputKind::Trigger, op) if op != CondOp::Is => Some(format!("«{}» — триггер: пишется просто when {}", c.input, c.input)),
                    _ => None,
                };
                if let Some(msg) = bad {
                    self.err(c.span, msg);
                    ok = false;
                }
                out.push(Cond { input: c.input.clone(), op: c.op, value: c.value });
            }
            if ok {
                m.transitions.push(Transition { from, to, conds: out, at_end: *at_end, blend: *blend });
                site.transitions.push(l.span);
            }
        }
        self.scene.doc.machines.push(m);
        self.scene.machines.insert(name.to_string(), site);
    }

    /// Weight-brush strokes over a skinned shape.
    fn weights(&mut self, node: &str, node_span: Span, strokes: &[crate::parser::StrokeAst], span: Span, close: usize) {
        if self.scene.weights.contains_key(node) {
            self.err(node_span, format!("веса «{node}» уже есть: пишите все мазки в один блок"));
            return;
        }
        let Some(i) = self.scene.doc.index_of(node) else {
            self.err(node_span, format!("нет объекта «{node}»"));
            return;
        };
        if self.scene.doc.nodes[i].skin.is_none() {
            self.err(node_span, format!("«{node}» не гнётся костями: сначала skin кость …"));
            return;
        }
        let mut paint = Vec::new();
        let mut errors = Vec::new();
        for st in strokes {
            let skin = self.scene.doc.nodes[i].skin.as_ref().unwrap();
            if !skin.bones.contains(&st.bone) {
                errors.push((st.bone_span, format!("кость «{}» не гнёт «{node}»: её нет в skin", st.bone)));
            }
            paint.push(motif_core::WeightStroke {
                bone: st.bone.clone(),
                radius: st.radius.max(0.1),
                amount: st.amount.clamp(-1.0, 1.0),
                points: st.points.iter().map(|&(x, y)| motif_core::kurbo::Point::new(x, y)).collect(),
            });
        }
        for (s, m) in errors {
            self.err(s, m);
        }
        self.scene.doc.nodes[i].skin.as_mut().unwrap().paint = paint;
        self.scene.weights.insert(node.to_string(), crate::WeightsSite { span, close, strokes: strokes.iter().map(|s| s.span).collect() });
    }

    fn note_block(&mut self, start: usize) {
        self.scene.blocks_start = Some(self.scene.blocks_start.map_or(start, |s| s.min(start)));
    }

    fn prop_path(&mut self, name: &str, span: Span) -> Option<Prop> {
        let p = Prop::from_path_name(name);
        if p.is_none() {
            self.err(span, format!("неизвестное свойство «{name}»: x, y, w, h, rot, sx, sy, opacity, r, points, inner, fill, stroke, stroke_w"));
        }
        p
    }

    fn stmts(&mut self, stmts: &[Stmt], parent: Option<usize>, generated: bool) {
        let symbol_top = std::mem::take(&mut self.symbol_top);
        for s in stmts {
            match s {
                Stmt::Artboard { name, width, height, props } => {
                    if let Some(span) = self.scene.board_tags {
                        self.err(span, "метки холста пишутся под его строкой artboard, а не над ней");
                    }
                    let ab = &mut self.scene.doc.artboard;
                    if let Some(n) = name {
                        ab.name = n.clone();
                    }
                    ab.width = *width;
                    ab.height = *height;
                    for p in props {
                        match p.key.as_str() {
                            "ui" => self.scene.doc.purpose = motif_core::Purpose::Ui,
                            "game" => self.scene.doc.purpose = motif_core::Purpose::Game,
                            "tile" => self.scene.doc.tile = motif_core::Tile::BOTH,
                            "tile-x" => self.scene.doc.tile.x = true,
                            "tile-y" => self.scene.doc.tile.y = true,
                            _ => {}
                        }
                        if p.key == "cell" {
                            let n = |v: Option<Value>| match v {
                                Some(Value::Num(n)) if n >= 0.0 && n.fract() == 0.0 && n < 1000.0 => Some(n as u32),
                                _ => None,
                            };
                            match (n(self.value(&p.values[0])), n(self.value(&p.values[1]))) {
                                (Some(c), Some(r)) => self.scene.board_cell = Some((c, r)),
                                _ => self.err(p.key_span, "cell: столбец и строка холста в сетке, целые от 0: cell 1 0"),
                            }
                            continue;
                        }
                        let Some(v) = p.values.first() else { continue };
                        match (p.key.as_str(), self.value(v)) {
                            ("bg", Some(Value::Color(c))) => self.scene.doc.artboard.background = c,
                            ("light", Some(Value::Num(a))) => self.scene.doc.light = a,
                            ("light", _) => self.err(p.values[0].span, "light: угол в градусах, куда падают тени (90 — вниз)"),
                            _ => {}
                        }
                    }
                }
                Stmt::Format => {}
                Stmt::Style { name_span, .. } => {
                    if parent.is_some() || generated || self.depth > 0 {
                        self.err(*name_span, "стиль пишется на верхнем уровне сцены, не внутри группы, цикла или символа");
                    }
                }
                Stmt::Theme { name_span, .. } => {
                    if parent.is_some() || generated || self.depth > 0 {
                        self.err(*name_span, "тема пишется на верхнем уровне сцены, не внутри группы, цикла или символа");
                    }
                }
                Stmt::Let { name, name_span, value } => {
                    let mut v = self.value(value);
                    // After `=` the color is made, not used: replacing a color leaves it alone.
                    if let Some(site) = self.scene.colors.last_mut().filter(|s| s.span == value.span) {
                        site.decl = true;
                    }
                    let top = parent.is_none() && !generated;
                    // The value the theme gives the name stands in for the one written here.
                    let themed = if top { self.theme_entry(name, false) } else { None };
                    let themed = match themed {
                        Some(crate::parser::ThemeEntryAst { name_span: at, value: crate::parser::ThemeValueAst::Value(value), .. }) => {
                            let given = self.value(&value);
                            if let Some(site) = self.scene.colors.last_mut().filter(|s| s.span == value.span) {
                                site.decl = true;
                            }
                            let theme = self.theme.clone().unwrap_or_default();
                            match (&v, &given) {
                                (Some(Value::Color(_)), Some(Value::Num(_))) => {
                                    self.err(at, format!("«{name}» в палитре цвет, а тема «{theme}» пишет число"));
                                    None
                                }
                                (Some(Value::Num(_)), Some(Value::Color(_))) => {
                                    self.err(at, format!("«{name}» в сцене число, а тема «{theme}» пишет цвет"));
                                    None
                                }
                                (_, None) => None,
                                _ => {
                                    v = given;
                                    Some(value)
                                }
                            }
                        }
                        Some(e) => {
                            let theme = self.theme.clone().unwrap_or_default();
                            self.err(e.name_span, format!("«{name}» в палитре цвет или число, а тема «{theme}» пишет градиент"));
                            None
                        }
                        None => None,
                    };
                    let decl = value.span;
                    let value = themed.as_ref().unwrap_or(value);
                    if top && self.gradients.contains_key(name) {
                        self.err(*name_span, format!("имя «{name}» уже у градиента палитры: цвету нужно другое"));
                        continue;
                    }
                    if top && let Some(Value::Color(color)) = v {
                        let swatch = crate::Swatch {
                            name: name.clone(),
                            name_span: *name_span,
                            color,
                            span: value.span,
                            literal: value.is_literal(),
                            themed: themed.is_some(),
                            decl,
                        };
                        match self.scene.palette.iter_mut().find(|s| s.name == *name) {
                            Some(s) => *s = swatch,
                            None => self.scene.palette.push(swatch),
                        }
                    }
                    if let Some(v) = v {
                        match v {
                            Value::Num(n) => self.vars.insert(name.clone(), Var::Num(n)),
                            Value::Color(c) => self.vars.insert(name.clone(), if top { Var::Swatch(c) } else { Var::Color(c) }),
                            Value::None => None,
                        };
                    }
                }
                Stmt::LetGradient { name, name_span, values } => {
                    if parent.is_some() || generated || self.depth > 0 {
                        self.err(*name_span, "градиент палитры пишется на верхнем уровне сцены, не внутри группы, цикла или символа");
                        continue;
                    }
                    if self.vars.contains_key(name) {
                        self.err(*name_span, format!("имя «{name}» уже у цвета или числа: градиенту палитры нужно другое"));
                        continue;
                    }
                    let Some((mut gradient, mut stops)) = self.gradient_of(values, *name_span, &format!("let {name} =")) else { continue };
                    let mut span = Span::new(values[0].span.start, values[values.len() - 1].span.end);
                    let decl = span;
                    // The gradient the theme gives the name stands in for the one written here.
                    let mut themed = false;
                    match self.theme_entry(name, false) {
                        Some(crate::parser::ThemeEntryAst { name_span: at, value: crate::parser::ThemeValueAst::Gradient(values), .. }) => {
                            if let Some(given) = self.gradient_of(&values, at, &format!("{name} =")) {
                                (gradient, stops) = given;
                                span = Span::new(values[0].span.start, values[values.len() - 1].span.end);
                                themed = true;
                            }
                        }
                        Some(e) => {
                            let theme = self.theme.clone().unwrap_or_default();
                            self.err(e.name_span, format!("«{name}» в палитре градиент, а тема «{theme}» пишет цвет или число"));
                        }
                        None => {}
                    }
                    let swatch = crate::GradientSwatch {
                        name: name.clone(),
                        name_span: *name_span,
                        gradient: gradient.clone(),
                        span,
                        stops: stops.clone(),
                        themed,
                        decl,
                    };
                    match self.scene.gradients.iter_mut().find(|s| s.name == *name) {
                        Some(s) => *s = swatch,
                        None => self.scene.gradients.push(swatch),
                    }
                    self.gradients.insert(name.clone(), (gradient, stops));
                }
                Stmt::World { props, span } => {
                    if parent.is_some() || self.scene.world.is_some() {
                        self.err(*span, "мир один на сцену и пишется на верхнем уровне: world gravity 0 900 wind 200 0");
                        continue;
                    }
                    self.scene.world = Some(*span);
                    let mut bad = Vec::new();
                    for p in props {
                        let nums: Vec<Option<f64>> = p
                            .values
                            .iter()
                            .map(|v| match self.value(v) {
                                Some(Value::Num(n)) => Some(n),
                                _ => None,
                            })
                            .collect();
                        let w = &mut self.scene.doc.world;
                        match (p.key.as_str(), nums.as_slice()) {
                            ("gravity", [Some(x), Some(y)]) => w.gravity = motif_core::kurbo::Vec2::new(*x, *y),
                            ("wind", [Some(x), Some(y)]) => w.wind = motif_core::kurbo::Vec2::new(*x, *y),
                            ("gust", [Some(g)]) if (0.0..=1.0).contains(g) => w.gust = *g,
                            ("gust", _) => bad.push((p.key_span, "gust — порывистость ветра от 0 (ровный) до 1: gust 0.4")),
                            _ => bad.push((p.key_span, "gravity и wind — два числа, X и Y: gravity 0 900, wind 200 0")),
                        }
                    }
                    for (span, msg) in bad {
                        self.err(span, msg);
                    }
                }
                Stmt::Directions { span, .. } => {
                    if parent.is_some() {
                        self.err(*span, "directions пишется на верхнем уровне сцены");
                    }
                }
                Stmt::Guide { vertical, at, locked, span } => {
                    if parent.is_some() {
                        self.err(*span, "направляющая пишется на верхнем уровне сцены");
                        continue;
                    }
                    match self.value(at) {
                        Some(Value::Num(v)) if v.is_finite() => {
                            self.scene.guides.push(crate::GuideLine { vertical: *vertical, at: v, locked: *locked, span: *span })
                        }
                        Some(_) => self.err(at.span, "место направляющей — число: guide x 120"),
                        None => {}
                    }
                }
                Stmt::Backdrop { file, props, span } => {
                    if parent.is_some() || self.scene.backdrop.is_some() {
                        self.err(*span, "подложка одна на сцену и пишется на верхнем уровне");
                        continue;
                    }
                    let mut b = Backdrop {
                        file: file.clone(),
                        x: 0.0,
                        y: 0.0,
                        scale: 1.0,
                        opacity: 0.5,
                        hidden: false,
                        sheet: None,
                        hide: Vec::new(),
                        show: Vec::new(),
                        span: *span,
                    };
                    let mut frames: Option<(f64, Span)> = None;
                    let (mut fps, mut frame) = (None, None);
                    for p in props {
                        if p.key == "hide" || p.key == "show" {
                            let names = p.values.iter().filter_map(|v| if let ValueKind::Path(n) = &v.kind { Some(n.clone()) } else { None });
                            if p.key == "hide" {
                                b.hide.extend(names)
                            } else {
                                b.show.extend(names)
                            }
                            continue;
                        }
                        let nums: Vec<f64> = p
                            .values
                            .iter()
                            .filter_map(|v| match self.value(v) {
                                Some(Value::Num(n)) => Some(n),
                                _ => None,
                            })
                            .collect();
                        if nums.len() != p.values.len() {
                            self.err(p.key_span, format!("«{}» у подложки ждёт числа", p.key));
                            continue;
                        }
                        match p.key.as_str() {
                            "at" => (b.x, b.y) = (nums[0], nums[1]),
                            "scale" => b.scale = nums[0].max(0.001),
                            "opacity" => b.opacity = nums[0].clamp(0.0, 1.0),
                            "sheet" if nums.iter().all(|n| n.fract() == 0.0 && (1.0..=4096.0).contains(n)) => {
                                b.sheet = Some(crate::Sheet::new(nums[0] as u32, nums[1] as u32));
                            }
                            "sheet" => self.err(p.key_span, "sheet — колонки и ряды кадров целыми числами: sheet 8 1"),
                            "frames" => frames = Some((nums[0], p.key_span)),
                            "fps" if nums[0] > 0.0 => fps = Some(nums[0]),
                            "fps" => self.err(p.key_span, "fps подложки — кадров в секунду, больше нуля"),
                            "frame" => frame = Some((nums[0], p.key_span)),
                            _ => b.hidden = true,
                        }
                    }
                    match &mut b.sheet {
                        Some(sheet) => {
                            if let Some((n, span)) = frames {
                                if n.fract() != 0.0 || n < 1.0 || n > (sheet.cols * sheet.rows) as f64 {
                                    self.err(span, format!("frames — сколько кадров в листе, от 1 до {}", sheet.cols * sheet.rows));
                                } else {
                                    sheet.frames = n as u32;
                                }
                            }
                            if let Some(fps) = fps {
                                sheet.fps = fps;
                            }
                            if let Some((n, span)) = frame {
                                if n.fract() != 0.0 || n < 0.0 || n >= sheet.frames as f64 {
                                    self.err(span, format!("frame — кадр листа от 0 до {}", sheet.frames - 1));
                                } else {
                                    sheet.frame = n as u32;
                                }
                            }
                        }
                        None => {
                            if let Some(span) = props.iter().find(|p| matches!(p.key.as_str(), "frames" | "fps" | "frame")).map(|p| p.key_span) {
                                self.err(span, "frames, fps и frame — у листа спрайтов: сначала sheet КОЛОНКИ РЯДЫ");
                            }
                        }
                    }
                    self.scene.backdrop = Some(b);
                }
                Stmt::Node(n) => {
                    self.node(n, parent, generated);
                }
                Stmt::Symbol { name_span, .. } => {
                    if parent.is_some() {
                        self.err(*name_span, "symbol пишется на верхнем уровне, не внутри group, for или другого символа");
                    }
                }
                Stmt::Use(u) => self.use_symbol(u, parent, generated),
                // Its lines are read in its place: see `include::spread`.
                Stmt::Include { .. } => {}
                Stmt::Tags { tags, span } => {
                    if symbol_top {
                        // The words the library finds the symbol by: read with the symbol.
                    } else if parent.is_some() || generated || self.depth > 0 {
                        self.err(
                            *span,
                            "tags пишется строкой внутри symbol (слова, по которым символ ищут в библиотеке) или под строкой artboard (метки холста для игры)",
                        );
                    } else if self.scene.board_tags.is_some() {
                        self.err(*span, "у холста уже есть строка tags: все слова пишутся в одной");
                    } else {
                        self.scene.board_tags = Some(*span);
                        for (w, _) in tags {
                            if !self.scene.doc.tags.iter().any(|t| t.to_lowercase() == w.to_lowercase()) {
                                self.scene.doc.tags.push(w.clone());
                            }
                        }
                    }
                }
                Stmt::Variant { name_span, .. } => {
                    if !symbol_top {
                        self.err(
                            *name_span,
                            "variant пишется строкой внутри symbol, не внутри group или for; у копии вариант выбирают в строке use: use Имя id variant имя",
                        );
                    }
                }
                Stmt::For { var, from, to, body } => {
                    let (Some(Value::Num(a)), Some(Value::Num(b))) = (self.value(from), self.value(to)) else {
                        self.err(from.span, "границы цикла должны быть числами");
                        continue;
                    };
                    let (a, b) = (a.round() as i64, b.round() as i64);
                    if b - a > 10_000 {
                        self.err(from.span, "слишком длинный цикл (больше 10 000 повторов)");
                        continue;
                    }
                    let saved = self.vars.get(var).copied();
                    for i in a..b {
                        self.vars.insert(var.clone(), Var::Num(i as f64));
                        self.stmts(body, parent, true);
                    }
                    match saved {
                        Some(v) => self.vars.insert(var.clone(), v),
                        None => self.vars.remove(var),
                    };
                }
                Stmt::Anim { .. }
                | Stmt::Override { .. }
                | Stmt::Machine { .. }
                | Stmt::Weights { .. }
                | Stmt::Parameter { .. }
                | Stmt::Driver { .. }
                | Stmt::Corrective { .. } => {
                    if parent.is_some() || generated {
                        self.err(Span::new(0, 0), "anim, machine, weights, override, parameter, driver и corrective пишутся на верхнем уровне");
                    }
                }
            }
        }
    }

    /// A number or colour for a symbol parameter.
    fn param_value(&mut self, v: &ValueAst) -> Option<Value> {
        match self.value(v)? {
            Value::None => {
                self.err(v.span, "параметр символа — число или цвет");
                None
            }
            v => Some(v),
        }
    }

    fn use_symbol(&mut self, u: &UseAst, parent: Option<usize>, generated: bool) {
        let Some((clip, params, body)) = self.symbols.get(&u.symbol).cloned() else {
            let known: Vec<&str> = self.scene.symbols.iter().map(|s| s.name.as_str()).collect();
            let hint = if known.is_empty() { "в сцене нет ни одного symbol".to_string() } else { format!("есть: {}", known.join(", ")) };
            self.err(u.symbol_span, format!("нет символа «{}»: {hint}", u.symbol));
            return;
        };
        if self.depth >= 16 {
            self.err(u.symbol_span, format!("символ «{}» вставлен сам в себя", u.symbol));
            return;
        }
        // Defaults, then the values written on the `use` line.
        let mut sites: Vec<ParamSite> = Vec::new();
        for p in &params {
            if let Some(value) = self.param_value(&p.value) {
                sites.push(ParamSite { name: p.name.clone(), value, span: None, editable: false, variant: false });
            }
        }
        // The variants of the symbol. Their values are read here, at the copy, where the names
        // of the palette are known; the variant of the copy gives its values over the defaults.
        let told = !self.variants_told.insert(u.symbol.clone());
        let before = self.errors.len();
        let mut hidden: Vec<(String, Span)> = Vec::new();
        let mut shown: Vec<(String, Span)> = Vec::new();
        let mut found = false;
        for s in &body {
            let Stmt::Variant { name, values, hide, show, .. } = s else { continue };
            let mine = !found && u.variant.as_ref().is_some_and(|v| &v.name == name);
            for p in values {
                let Some(value) = self.param_value(&p.value) else { continue };
                if !told
                    && let Some(known) = self
                        .scene
                        .symbols
                        .iter_mut()
                        .filter(|s| s.name == u.symbol)
                        .flat_map(|s| &mut s.variants)
                        .filter(|v| v.name == *name)
                        .flat_map(|v| &mut v.values)
                        .find(|v| v.name == p.name)
                {
                    known.value = Some(value);
                }
                if let Some(site) = sites.iter_mut().find(|s| mine && s.name == p.name) {
                    *site = ParamSite { name: p.name.clone(), value, span: None, editable: false, variant: true };
                }
            }
            if mine {
                found = true;
                hidden.clone_from(hide);
                shown.clone_from(show);
            }
        }
        if told {
            self.errors.truncate(before);
        }
        if let Some(v) = u.variant.as_ref().filter(|_| !found) {
            let names: Vec<&str> = self.scene.symbols.iter().filter(|s| s.name == u.symbol).flat_map(|s| s.variants.iter().map(|v| v.name.as_str())).collect();
            let hint = if names.is_empty() { "у него нет вариантов".to_string() } else { format!("есть: {}", names.join(", ")) };
            self.err(v.name_span, format!("у символа «{}» нет варианта «{}»: {hint}", u.symbol, v.name));
        }
        for p in &u.params {
            let Some(site) = sites.iter().position(|s| s.name == p.name) else {
                let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
                let hint = if names.is_empty() { "у него нет параметров".to_string() } else { format!("есть: {}", names.join(", ")) };
                self.err(p.name_span, format!("у символа «{}» нет параметра «{}»: {hint}", u.symbol, p.name));
                continue;
            };
            if let Some(value) = self.param_value(&p.value) {
                sites[site] = ParamSite { name: p.name.clone(), value, span: Some(p.value.span), editable: p.value.is_literal() && !generated, variant: false };
            }
        }
        let Some(index) = self.node(&u.node, parent, generated) else { return };
        let id = self.scene.doc.nodes[index].id.clone();
        self.scene.doc.nodes[index].clip |= clip;
        let saved_vars = self.vars.clone();
        let saved_prefix = std::mem::replace(&mut self.prefix, format!("{id}-"));
        for p in &sites {
            let var = match p.value {
                Value::Num(n) => Var::Num(n),
                Value::Color(c) => Var::Color(c),
                Value::None => continue,
            };
            self.vars.insert(p.name.clone(), var);
        }
        // The copy the symbol is edited through: its objects are the lines of the symbol
        // themselves. For every other copy the lines are shared, as the lines of a loop are.
        // A symbol of an included file is changed in that file: here its lines are not written.
        let foreign = self.scene.symbols.iter().find(|s| s.name == u.symbol).is_some_and(|s| self.scene.included(s.span).is_some());
        let edited = !foreign && self.editing.as_deref() == Some(id.as_str());
        if edited {
            self.scene.editing = Some(id.clone());
        }
        let variant = u.variant.as_ref().filter(|_| found).map(|v| (v.name.clone(), v.span));
        self.scene.instances.insert(id.clone(), Instance { symbol: u.symbol.clone(), params: sites, variant });
        self.depth += 1;
        self.symbol_top = true;
        self.stmts(&body, Some(index), !edited);
        self.symbol_top = false;
        self.depth -= 1;
        // What the variant hides and what it shows. The copy a symbol is edited through is the
        // symbol itself: every object is as its own line says.
        for (visible, parts) in [(false, hidden), (true, shown)] {
            for (part, span) in parts {
                let whole = format!("{id}-{part}");
                match self.scene.doc.nodes[index..].iter_mut().find(|n| n.id == whole) {
                    Some(node) if !edited => node.visible = visible,
                    Some(_) => {}
                    None => {
                        if self.hide_told.insert(span.start) {
                            let what = if visible { "показать" } else { "скрыть" };
                            self.err(span, format!("в символе «{}» нет объекта «{part}»: вариант не может его {what}", u.symbol));
                        }
                    }
                }
            }
        }
        self.prefix = saved_prefix;
        self.vars = saved_vars;
    }

    /// `title.content = "Купить"` in `override`: the words of one text, set over what its line
    /// says. A text of a symbol or of a loop has one line for every copy; this is how one copy
    /// gets words of its own.
    fn own_text(&mut self, e: &crate::parser::OverrideAst) {
        let Some(index) = self.scene.doc.index_of(&e.node) else {
            self.err(e.span, format!("нет объекта «{}»", e.node));
            return;
        };
        let ValueKind::Path(words) = &e.value.kind else { return };
        let Some(old) = self.scene.doc.nodes[index].text.clone() else {
            self.err(e.span, format!("«{}» не текст: content бывает только у text", e.node));
            return;
        };
        self.scene.override_entries.push((e.node.clone(), Span::new(e.span.start, e.value.span.end)));
        // While a symbol is edited through a copy, the copy shows the symbol itself.
        if crate::symbol::edited_part(&self.scene, &e.node).is_some() {
            return;
        }
        let content = crate::content::decode_content(words);
        let made = match &old.font {
            Some(font) => motif_core::TextShape::new(&content, &font.data),
            None => Err("у текста нет шрифта".to_string()),
        };
        match made {
            Ok(mut shape) => {
                shape.font.clone_from(&old.font);
                let node = &mut self.scene.doc.nodes[index];
                let b = shape.bounds(&node.text_style);
                (node.width, node.height) = (b.width(), b.height());
                node.text = Some(std::sync::Arc::new(shape));
                self.scene.own_texts.insert(e.node.clone(), e.value.span);
            }
            Err(message) => self.err(e.value.span, message),
        }
    }

    fn node(&mut self, n: &NodeAst, parent: Option<usize>, generated: bool) -> Option<usize> {
        let id = self.template(&n.id, n.id_span)?;
        let id = format!("{}{id}", self.prefix);
        // Every object written so far has its place recorded under its id.
        if self.scene.sites.contains_key(&id) {
            self.err(n.id_span, format!("id «{id}» уже занят"));
            return None;
        }
        let mut node = Node::new(id.clone(), n.kind);
        node.name = n.name.clone();
        node.parent = parent;
        // The style of the object: its properties come first, except the ones the object writes
        // itself. The object's own word wins.
        let mut style_props: Vec<crate::parser::PropAst> = Vec::new();
        let mut style_name = None;
        if let Some(p) = n.props.iter().find(|p| p.key == "style")
            && let Some(ValueKind::Ref(name)) = p.values.first().map(|v| &v.kind)
        {
            match self.styles.get(name) {
                Some(props) => {
                    // `no shadow` is the object's own word too: it has none.
                    let refused = |p: &crate::parser::PropAst| match p.values.first().map(|v| &v.kind) {
                        Some(ValueKind::Ref(key)) if p.key == "no" => Some(key.clone()),
                        _ => None,
                    };
                    let own: Vec<String> = n.props.iter().map(|p| refused(p).unwrap_or(p.key.clone())).collect();
                    let own: Vec<&str> = own.iter().map(String::as_str).collect();
                    style_props = props.iter().filter(|sp| crate::styles::taken(&sp.key, n.kind, &own)).cloned().collect();
                    self.scene.styled.insert(id.clone(), name.clone());
                    if self.style_uses_seen.insert(p.key_span.start) {
                        let whole = |p: &crate::parser::PropAst| Span::new(p.key_span.start, p.values.last().map_or(p.key_span.end, |v| v.span.end));
                        self.scene.style_uses.push(crate::StyleUse {
                            style: name.clone(),
                            span: whole(p),
                            name_span: p.values[0].span,
                            kind: n.kind,
                            own: n
                                .props
                                .iter()
                                .filter(|p| p.key == "no" || crate::parser::STYLE_KEYS.contains(&p.key.as_str()))
                                .map(|p| (refused(p).map_or(p.key.clone(), |key| format!("no {key}")), whole(p)))
                                .collect(),
                        });
                    }
                    style_name = Some(name.clone());
                }
                None => {
                    let known: Vec<&str> = self.scene.styles.iter().map(|s| s.name.as_str()).collect();
                    let hint = if known.is_empty() {
                        "добавьте строку style с этим именем".to_string()
                    } else {
                        format!("есть: {}", known.join(", "))
                    };
                    self.err(p.values[0].span, format!("нет стиля «{name}»: {hint}"));
                }
            }
        }
        let styled_count = style_props.len();
        let errors_before = self.errors.len();
        // Whether the property being read comes from the style: such a value is not written on
        // the object's line, so no place is recorded for it and an edit adds the object's own.
        // The palette name it uses is still the object's: the web export and the panels show it.
        let from_style = std::cell::Cell::new(false);
        let record = |scene: &mut Scene, prop: Prop, v: &ValueAst, paired: Option<Prop>| {
            if let ValueKind::Ref(name) = &v.kind {
                scene.refs.insert((id.clone(), prop), name.clone());
            }
            if from_style.get() {
                return;
            }
            scene.sources.insert((id.clone(), prop), Source { span: v.span, editable: v.is_literal() && !generated, paired, from_override: false });
        };
        let mut content = String::new();
        let mut font: Option<String> = None;
        let mut part_span = None;
        let mut role_span = None;
        let mut dial_span: Option<Span> = None;
        let mut radio_span: Option<Span> = None;
        let mut ik: Option<(String, Span)> = None;
        let (mut chain, mut flip) = (2, false);
        let mut skin: Option<Vec<(String, Span)>> = None;
        let mut sharp = motif_core::Skin::SHARP;
        let mut soft: Option<motif_core::Soft> = None;
        let mut on: Option<(String, Span)> = None;
        let mut gravity: Option<f64> = None;
        let mut gravity_span: Option<Span> = None;
        let mut range: Option<(f64, Span)> = None;
        let mut cone: Option<(f64, Span)> = None;
        let mut emit: Option<motif_core::Emitter> = None;
        let (mut has_emit, mut emit_only) = (false, None);
        let mut rope: Option<motif_core::Rope> = None;
        let (mut pins, mut wind, mut rope_only): (Option<Vec<motif_core::Pin>>, Option<f64>, Option<Span>) = (None, None, None);
        let mut ties: Vec<(String, Span)> = Vec::new();
        let mut hang: Option<(String, f64, Span)> = None;
        let mut links: Option<(String, Span)> = None;
        let mut morph: Option<Vec<(String, Span)>> = None;
        let mut marks: Option<(Vec<motif_core::MorphLink>, Vec<Span>, Span)> = None;
        let mut fluid: Option<motif_core::Fluid> = None;
        let mut flow: Option<(f64, Span)> = None;
        let mut roll: Option<(motif_core::Roll, Span)> = None;
        let mut warps = Vec::new();
        let mut repeat: Option<(RepeatKind, Vary, bool, Span)> = None;
        for (at, p) in style_props.iter().chain(&n.props).enumerate() {
            from_style.set(at < styled_count);
            if at == styled_count
                && let Some(name) = &style_name
                && !self.styles_told.insert(name.clone())
            {
                // What is wrong in a style is told once, not for every object that takes it.
                self.errors.truncate(errors_before);
            }
            if !generated && !from_style.get() {
                let end = p.values.last().map_or(p.key_span.end, |v| v.span.end);
                // `no shadow` is kept under both words: an object may refuse several properties.
                let key = match p.values.first().map(|v| &v.kind) {
                    Some(ValueKind::Ref(refused)) if p.key == "no" => format!("no {refused}"),
                    _ => p.key.clone(),
                };
                self.scene.prop_spans.insert((id.clone(), key), Span::new(p.key_span.start, end));
            }
            let vals: Vec<Option<Value>> = match p.key.as_str() {
                "forms" | "match" | "d" | "content" | "font" | "align" | "ik" | "skin" | "on" | "pin" | "tie" | "hang" | "links" | "morph" => Vec::new(),
                // The first value of a gradient is its kind word, not a name.
                // A gradient reads its own values: its kind word, or the name of a palette one.
                "gradient" | "stroke-gradient" => Vec::new(),
                // Keywords, not names: `cap round`, `blend multiply`.
                "cap" | "join" | "blend" | "stack" | "anchor" | "ui" | "part" | "radio" | "combine" | "style" | "no" | "repeat" => Vec::new(),
                // `dial turn 300`: the way is a word, the arc a number (or `{arc}`).
                "dial" => p.values.iter().map(|v| if matches!(&v.kind, ValueKind::Ref(_)) { None } else { self.value(v) }).collect(),
                // `cross` is a keyword of the hatching.
                "hatch" => p.values.iter().map(|v| if matches!(&v.kind, ValueKind::Ref(t) if t == "cross") { None } else { self.value(v) }).collect(),
                _ => p.values.iter().map(|v| self.value(v)).collect(),
            };
            let num = |i: usize| vals.get(i).copied().flatten().and_then(Value::as_num);
            let bad = |ev: &mut Self| ev.err(p.key_span, format!("неверное значение для «{}»", p.key));
            match p.key.as_str() {
                "at" => match (num(0), num(1)) {
                    (Some(x), Some(y)) => {
                        node.x = x;
                        node.y = y;
                        record(&mut self.scene, Prop::X, &p.values[0], None);
                        record(&mut self.scene, Prop::Y, &p.values[1], None);
                    }
                    _ => bad(self),
                },
                "r" if p.values.len() > 1 => {
                    let r: Vec<f64> = (0..p.values.len()).filter_map(num).collect();
                    if r.len() != p.values.len() {
                        bad(self);
                        continue;
                    }
                    // CSS border-radius order: top left, top right, bottom right, bottom left.
                    let radii = match r[..] {
                        [a, b] => [a, b, a, b],
                        [a, b, c] => [a, b, c, b],
                        [a, b, c, d, ..] => [a, b, c, d],
                        _ => [r[0]; 4],
                    };
                    node.radius = radii[0];
                    node.radii = Some(radii);
                }
                "skew" => match (num(0), num(1)) {
                    (Some(a), b) if p.values.len() == 1 || b.is_some() => {
                        node.skew_x = a;
                        node.skew_y = b.unwrap_or(0.0);
                        if p.values.len() == 2 {
                            record(&mut self.scene, Prop::SkewX, &p.values[0], None);
                            record(&mut self.scene, Prop::SkewY, &p.values[1], None);
                        } else {
                            // One value is skewX; editing skewY rewrites both.
                            record(&mut self.scene, Prop::SkewX, &p.values[0], Some(Prop::SkewY));
                            record(&mut self.scene, Prop::SkewY, &p.values[0], Some(Prop::SkewX));
                        }
                    }
                    _ => bad(self),
                },
                "pivot" => match (num(0), num(1)) {
                    (Some(x), Some(y)) => node.pivot = motif_core::kurbo::Vec2::new(x, y),
                    _ => bad(self),
                },
                "dash" => {
                    let d: Vec<f64> = (0..p.values.len()).filter_map(num).collect();
                    if d.len() != p.values.len() || d.iter().any(|v| *v < 0.0) {
                        bad(self);
                        continue;
                    }
                    // `dash 0` is a solid line.
                    node.dash = if d.iter().all(|v| *v == 0.0) { Vec::new() } else { d };
                }
                "cap" | "join" | "blend" => {
                    let word = match &p.values[0].kind {
                        ValueKind::Ref(w) => w.as_str(),
                        ValueKind::None => "none",
                        _ => "",
                    };
                    let ok = match p.key.as_str() {
                        "cap" => motif_core::Cap::from_keyword(word).map(|c| node.cap = c).is_some(),
                        "join" => motif_core::Join::from_keyword(word).map(|j| node.join = j).is_some(),
                        _ => motif_core::Blend::from_keyword(word).map(|b| node.blend = b).is_some(),
                    };
                    if !ok {
                        let choices = match p.key.as_str() {
                            "cap" => "butt, round, square".to_string(),
                            "join" => "miter, round, bevel".to_string(),
                            _ => motif_core::Blend::ALL.map(|b| b.keyword()).join(", "),
                        };
                        self.err(p.values[0].span, format!("«{}»: ожидалось одно из: {choices}", p.key));
                    }
                }
                "shadow" => {
                    let color = vals.last().copied().flatten().and_then(|v| if let Value::Color(c) = v { Some(c) } else { None });
                    let nums: Vec<f64> = (0..p.values.len() - 1).filter_map(num).collect();
                    match (color, nums.len() == p.values.len() - 1) {
                        (Some(color), true) => {
                            node.shadow = Some(motif_core::Shadow { dx: nums[0], dy: nums[1], blur: nums.get(2).copied().unwrap_or(0.0).max(0.0), color });
                            record(&mut self.scene, Prop::ShadowX, &p.values[0], None);
                            record(&mut self.scene, Prop::ShadowY, &p.values[1], None);
                            record(&mut self.scene, Prop::ShadowColor, p.values.last().unwrap(), None);
                            if nums.len() == 3 {
                                record(&mut self.scene, Prop::ShadowBlur, &p.values[2], None);
                            }
                        }
                        _ => self.err(p.key_span, "тень: shadow x y [размытие] #цвет, например shadow 0 4 8 #00000055"),
                    }
                }
                "inset" => {
                    let color = vals.last().copied().flatten().and_then(|v| if let Value::Color(c) = v { Some(c) } else { None });
                    let nums: Vec<f64> = (0..p.values.len() - 1).filter_map(num).collect();
                    match (color, nums.len() == p.values.len() - 1) {
                        (Some(color), true) => {
                            node.inset = Some(motif_core::Shadow { dx: nums[0], dy: nums[1], blur: nums.get(2).copied().unwrap_or(0.0).max(0.0), color });
                            record(&mut self.scene, Prop::InsetX, &p.values[0], None);
                            record(&mut self.scene, Prop::InsetY, &p.values[1], None);
                            record(&mut self.scene, Prop::InsetColor, p.values.last().unwrap(), None);
                            if nums.len() == 3 {
                                record(&mut self.scene, Prop::InsetBlur, &p.values[2], None);
                            }
                        }
                        _ => self.err(p.key_span, "внутренняя тень: inset x y [размытие] #цвет, например inset 0 3 6 #00000088"),
                    }
                }
                "glow" => {
                    let color = vals.last().copied().flatten().and_then(|v| if let Value::Color(c) = v { Some(c) } else { None });
                    let nums: Vec<f64> = (0..p.values.len() - 1).filter_map(num).collect();
                    match (color, nums.len() == p.values.len() - 1) {
                        (Some(color), true) => {
                            node.glow = Some(motif_core::Glow { size: nums[0].max(0.0), spread: nums.get(1).copied().unwrap_or(0.0).max(0.0), color });
                            record(&mut self.scene, Prop::Glow, &p.values[0], None);
                        }
                        _ => self.err(p.key_span, "свечение: glow размер [разлив] #цвет, например glow 12 #ffd34d или glow 16 4 #6f93ffcc"),
                    }
                }
                "noise" => match (num(0), p.values.get(1).map(|_| num(1))) {
                    (Some(amount), None | Some(Some(_))) => {
                        let size = num(1).unwrap_or(motif_core::Noise::DEFAULT.size);
                        if size <= 0.0 {
                            bad(self);
                            continue;
                        }
                        node.noise = Some(motif_core::Noise { amount: amount.clamp(0.0, 1.0), size });
                        record(&mut self.scene, Prop::Noise, &p.values[0], None);
                    }
                    _ => self.err(p.key_span, "шум: noise сила [размер крупинки], например noise 0.15 или noise 0.2 2"),
                },
                "size" | "scale" => {
                    let (pa, pb) = if p.key == "size" { (Prop::Width, Prop::Height) } else { (Prop::ScaleX, Prop::ScaleY) };
                    match (num(0), num(1)) {
                        (Some(a), Some(b)) => {
                            node.set(pa, Value::Num(a));
                            node.set(pb, Value::Num(b));
                            record(&mut self.scene, pa, &p.values[0], None);
                            record(&mut self.scene, pb, &p.values[1], None);
                        }
                        (Some(a), None) if p.values.len() == 1 => {
                            node.set(pa, Value::Num(a));
                            node.set(pb, Value::Num(a));
                            record(&mut self.scene, pa, &p.values[0], Some(pb));
                            record(&mut self.scene, pb, &p.values[0], Some(pa));
                        }
                        _ => bad(self),
                    }
                }
                "stroke" => {
                    match vals[0] {
                        Some(Value::Color(c)) => node.stroke = Some(c),
                        Some(Value::None) => node.stroke = None,
                        _ => {
                            bad(self);
                            continue;
                        }
                    }
                    record(&mut self.scene, Prop::StrokeColor, &p.values[0], None);
                    node.stroke_width = 2.0;
                    if p.values.len() > 1 {
                        match num(1) {
                            Some(w) => {
                                node.stroke_width = w;
                                record(&mut self.scene, Prop::StrokeWidth, &p.values[1], None);
                            }
                            None => bad(self),
                        }
                    }
                }
                "fill" => match vals[0] {
                    Some(v @ (Value::Color(_) | Value::None)) => {
                        node.set(Prop::Fill, v);
                        record(&mut self.scene, Prop::Fill, &p.values[0], None);
                    }
                    _ => bad(self),
                },
                "len" | "ik" | "chain" | "flip" if n.kind != ShapeKind::Bone => {
                    self.err(p.key_span, format!("«{}» бывает только у bone", p.key));
                }
                "len" => match num(0) {
                    Some(v) => {
                        node.width = v;
                        record(&mut self.scene, Prop::Width, &p.values[0], None);
                    }
                    None => bad(self),
                },
                "ik" => {
                    if let ValueKind::Path(t) = &p.values[0].kind {
                        ik = Some((t.clone(), p.values[0].span));
                    }
                }
                "chain" => match num(0) {
                    Some(v) if v >= 1.0 && v.fract() == 0.0 => chain = v as usize,
                    _ => self.err(p.key_span, "chain — сколько костей гнёт IK, целое от 1: chain 2"),
                },
                "flip" => flip = true,
                "skin" | "skin-sharp" if n.kind.is_container() => {
                    self.err(p.key_span, "кости гнут фигуры: skin бывает у rect, ellipse, path и других фигур, но не у group и bone");
                }
                "skin" => {
                    skin = Some(p.values.iter().filter_map(|v| if let ValueKind::Path(b) = &v.kind { Some((b.clone(), v.span)) } else { None }).collect())
                }
                "skin-sharp" => match num(0) {
                    Some(v) if v > 0.0 => sharp = v,
                    _ => bad(self),
                },
                "gravity" => match num(0) {
                    Some(v) => {
                        gravity = Some(v);
                        gravity_span = Some(p.key_span);
                    }
                    None => self.err(p.key_span, "«gravity»: gravity — ускорение вниз в единицах артборда за секунду²: gravity 900"),
                },
                "emit" | "burst" | "life" | "speed" | "angle" | "spread" | "drag" | "fade" | "grow" | "spin" if n.kind.is_container() => {
                    self.err(p.key_span, format!("«{}» бывает у фигур: источником частиц становится фигура", p.key));
                }
                "emit" | "burst" | "life" | "speed" | "angle" | "spread" | "drag" | "fade" | "grow" | "spin" => {
                    let e = emit.get_or_insert_with(motif_core::Emitter::default);
                    if p.key != "emit" {
                        emit_only = emit_only.or(Some(p.key_span));
                    }
                    let v = if p.key == "emit" && p.values.is_empty() { Some(e.rate) } else { num(0) };
                    let ok = match (p.key.as_str(), v) {
                        ("emit", Some(v)) if v >= 0.0 => {
                            e.rate = v;
                            has_emit = true;
                            true
                        }
                        ("burst", Some(v)) if v >= 0.0 => {
                            e.burst = v;
                            true
                        }
                        ("life", Some(v)) if v > 0.0 => {
                            e.life = v;
                            true
                        }
                        ("speed", Some(v)) => {
                            e.speed = v;
                            true
                        }
                        ("angle", Some(v)) => {
                            e.angle = v;
                            true
                        }
                        ("spread", Some(v)) if v >= 0.0 => {
                            e.spread = v;
                            true
                        }
                        ("drag", Some(v)) if (0.0..=1.0).contains(&v) => {
                            e.drag = v;
                            true
                        }
                        ("fade", Some(v)) if (0.0..=1.0).contains(&v) => {
                            e.fade = v;
                            true
                        }
                        ("grow", Some(v)) if v >= 0.0 => {
                            e.grow = v;
                            true
                        }
                        ("spin", Some(v)) => {
                            e.spin = v;
                            true
                        }
                        _ => false,
                    };
                    if !ok {
                        let hint = match p.key.as_str() {
                            "emit" => "emit — частиц в секунду, 0 и больше: emit 30",
                            "burst" => "burst — сколько частиц сразу при старте: burst 20",
                            "life" => "life — сколько секунд живёт частица, больше 0: life 1.2",
                            "spread" => "spread — ширина конуса вылета в градусах: spread 40",
                            "drag" | "fade" => "значение от 0 до 1",
                            "grow" => "grow — размер в конце жизни относительно начала, 0 и больше: grow 0.2",
                            _ => "нужно число",
                        };
                        self.err(p.key_span, format!("«{}»: {hint}", p.key));
                    }
                }
                "soft" | "pressure" | "friction" | "damp" | "drive" if n.kind.is_container() => {
                    self.err(p.key_span, format!("«{}» бывает у фигур: мягким телом становится контур", p.key));
                }
                "soft" | "pressure" | "friction" | "damp" | "drive" => {
                    let s = soft.get_or_insert_with(motif_core::Soft::default);
                    let v = num(0);
                    let unit = |v: Option<f64>| v.filter(|v| (0.0..=1.0).contains(v));
                    let ok = match p.key.as_str() {
                        "soft" if p.values.is_empty() => true,
                        "soft" => unit(v).map(|v| s.stiff = v).is_some(),
                        "friction" => unit(v).map(|v| s.friction = v).is_some(),
                        "damp" => unit(v).map(|v| s.damp = v).is_some(),
                        "drive" => unit(v).map(|v| s.drive = v).is_some(),
                        "pressure" => v.filter(|v| *v >= 0.0).map(|v| s.pressure = v).is_some(),
                        _ => false,
                    };
                    if !ok {
                        let hint = match p.key.as_str() {
                            "pressure" => "pressure — объём относительно нарисованного, 0 и больше: pressure 1",
                            _ => "значение от 0 до 1",
                        };
                        self.err(p.key_span, format!("«{}»: {hint}", p.key));
                    }
                }
                "jiggle" if n.kind != ShapeKind::Bone => {
                    self.err(p.key_span, "«jiggle» бывает только у bone: кость покачивается вслед за родительской");
                }
                "spring" | "jiggle" => {
                    let d = motif_core::Spring::default();
                    let freq = if p.values.is_empty() { Some(d.freq) } else { num(0) };
                    let damp = if p.values.len() < 2 { Some(d.damp) } else { num(1) };
                    match (freq, damp) {
                        (Some(freq), Some(damp)) if freq > 0.0 && freq <= motif_core::Spring::MAX_FREQ && damp >= 0.0 => {
                            let s = Some(motif_core::Spring { freq, damp });
                            if p.key == "spring" { node.spring = s } else { node.jiggle = s }
                        }
                        _ => self.err(
                            p.key_span,
                            format!("«{}» — частота в колебаниях за секунду (больше 0, до 30) и затухание от 0 (1 — без перелёта): {} 3 0.3", p.key, p.key),
                        ),
                    }
                }
                "squash" => {
                    let d = motif_core::Squash::default();
                    let at = |i: usize, def: f64| if p.values.len() <= i { Some(def) } else { num(i) };
                    match (at(0, d.amount), at(1, d.spring.freq), at(2, d.spring.damp)) {
                        (Some(amount), Some(freq), Some(damp)) if amount >= 0.0 && freq > 0.0 && freq <= motif_core::Spring::MAX_FREQ && damp >= 0.0 => {
                            node.squash = Some(motif_core::Squash { amount, spring: motif_core::Spring { freq, damp } });
                        }
                        _ => {
                            self.err(p.key_span, "«squash» — сила (0 и больше, 1 — вдвое длиннее на 1000 ед/с), частота (до 30) и затухание: squash 0.5 4 0.3")
                        }
                    }
                }
                "on" => match &p.values[0].kind {
                    ValueKind::Path(t) => on = Some((t.clone(), p.values[0].span)),
                    _ => self.err(p.key_span, "on — на каком шаре лежит объект: on planet"),
                },
                "wrap" => node.wrap = true,
                "rope" | "cloth" if n.kind.is_container() => self.err(p.key_span, format!("«{}» бывает у фигур: верёвкой или тканью становится контур", p.key)),
                "rope" | "cloth" => {
                    let mut r = if p.key == "cloth" { motif_core::Rope::cloth() } else { motif_core::Rope::default() };
                    let at = |i: usize, def: f64| if p.values.len() <= i { Some(def) } else { num(i) };
                    match (at(0, r.stiff), at(1, r.damp)) {
                        (Some(stiff), Some(damp)) if (0.0..=1.0).contains(&stiff) && (0.0..=1.0).contains(&damp) => {
                            (r.stiff, r.damp) = (stiff, damp);
                            rope = Some(r);
                        }
                        _ => self.err(p.key_span, format!("«{}» — жёсткость от 0 до 1 (1 не тянется) и затухание от 0 до 1: {} 1 0.02", p.key, p.key)),
                    }
                }
                "pin" => {
                    rope_only = rope_only.or(Some(p.key_span));
                    let mut list = Vec::new();
                    for v in &p.values {
                        match &v.kind {
                            ValueKind::None => {}
                            ValueKind::Ref(w) => match motif_core::Pin::from_word(w) {
                                Some(pin) => list.push(pin),
                                None => self.err(
                                    v.span,
                                    "pin: у верёвки start, end; у ткани top, bottom, left, right, top-left, top-right, bottom-left, bottom-right; none — ничего",
                                ),
                            },
                            _ => self.err(v.span, "pin — где закреплено: pin start end, pin top, pin none"),
                        }
                    }
                    pins = Some(list);
                }
                "wind" => {
                    rope_only = rope_only.or(Some(p.key_span));
                    match num(0) {
                        Some(v) => wind = Some(v),
                        None => self.err(p.key_span, "«wind»: сила ветра вправо (меньше нуля — влево): wind 300"),
                    }
                }
                "tie" => {
                    rope_only = rope_only.or(Some(p.key_span));
                    ties = p.values.iter().filter_map(|v| if let ValueKind::Path(t) = &v.kind { Some((t.clone(), v.span)) } else { None }).collect();
                }
                "links" if n.kind.is_container() => self.err(p.key_span, "«links» бывает у фигур: звеном цепи служит фигура"),
                "hang" => {
                    let f = match p.values.get(1) {
                        None => Some(1.0),
                        Some(v) => self.value(v).and_then(|v| v.as_num()).filter(|f| (0.0..=1.0).contains(f)),
                    };
                    match (&p.values[0].kind, f) {
                        (ValueKind::Path(t), Some(f)) => hang = Some((t.clone(), f, p.values[0].span)),
                        _ => self.err(p.key_span, "hang — на какой верёвке висит объект и где: 0 начало, 1 конец: hang rope 1"),
                    }
                }
                "links" => {
                    if let ValueKind::Path(t) = &p.values[0].kind {
                        links = Some((t.clone(), p.values[0].span));
                    }
                }
                "extrude" if n.kind.is_container() => self.err(p.key_span, "«extrude» бывает у фигур: в глубину выдавливается контур"),
                "extrude" => match (num(0), if p.values.len() > 1 { num(1) } else { Some(1.0) }) {
                    (Some(d), Some(t)) if d != 0.0 && t >= 0.0 => {
                        node.body = Some(motif_core::Body { depth: d, taper: t });
                        record(&mut self.scene, Prop::Depth, &p.values[0], None);
                        if let Some(v) = p.values.get(1) {
                            record(&mut self.scene, Prop::Taper, v, None);
                        }
                    }
                    _ => self.err(p.key_span, "extrude — глубина и сужение задней грани (1 — призма, 0 — конус): extrude 60, extrude 120 0"),
                },
                "deform" => match (num(0), num(1)) {
                    (Some(w),Some(h)) if n.kind == ShapeKind::Group && w.is_finite() && h.is_finite() && w>0.0 && h>0.0 => node.lattice=Some(motif_core::Lattice::new(w,h)),
                    _ => self.err(p.key_span,"deform — положительные ширина и высота сетки на group: deform 240 300"),
                },
                "forms" => {
                    if n.kind != ShapeKind::Path { self.err(p.key_span,"forms — векторные формы path"); }
                    let mut forms=motif_core::Forms::default();
                    for v in &p.values {
                        if let ValueKind::Path(text)=&v.kind {
                            match motif_core::kurbo::BezPath::from_svg(text) {
                                Ok(path) if !path.elements().is_empty() && path.elements().iter().all(|el| el.is_finite()) => forms.shapes.push(path),
                                _=>self.err(v.span,"неверный векторный контур формы"),
                            }
                        } else { self.err(v.span,"форма пишется строкой SVG-пути в кавычках"); }
                    }
                    node.forms=Some(forms);
                },
                "contour" | "visible" => {
                    let prop=Prop::from_path_name(&p.key).unwrap();
                    if let Some(v)=num(0).filter(|v| v.is_finite()) {
                        warps.push((prop,v)); record(&mut self.scene,prop,&p.values[0],None);
                    } else { bad(self); }
                },
                k if matches!(Prop::from_path_name(k),Some(Prop::WarpX(_) | Prop::WarpY(_))) => {
                    let prop=Prop::from_path_name(k).unwrap();
                    if let Some(v)=num(0).filter(|v| v.is_finite() && v.abs()<=1e6) {
                        warps.push((prop,v)); record(&mut self.scene,prop,&p.values[0],None);
                    } else { bad(self); }
                },
                "match" => {
                    let (mut links, mut spans) = (Vec::new(), Vec::new());
                    for v in &p.values {
                        let ValueKind::Path(text) = &v.kind else {
                            self.err(v.span, "метки пишутся в кавычках: match \"0>1 0:0=0:0\"");
                            continue;
                        };
                        match crate::marks::parse(text) {
                            Ok(got) => {
                                spans.extend(std::iter::repeat_n(v.span, got.len()));
                                links.extend(got);
                            }
                            Err(e) => self.err(v.span, e),
                        }
                    }
                    marks = Some((links, spans, p.key_span));
                }
                "morph" if n.kind.is_container() => self.err(p.key_span, "«morph» бывает у фигур: перетекает контур"),
                "morph" => {
                    let ids: Vec<_> = p.values.iter().filter_map(|v| if let ValueKind::Path(t) = &v.kind { Some((t.clone(), v.span)) } else { None }).collect();
                    let amount = p.values.get(ids.len());
                    match amount.map(|v| self.value(v).and_then(|v| v.as_num())) {
                        Some(None) => self.err(p.key_span, "morph — в какие фигуры перетекает и насколько: morph star heart 0.5"),
                        Some(Some(a)) if a < 0.0 => self.err(p.key_span, "«morph»: насколько перетекла фигура, от 0 — morph star 0.5"),
                        a => {
                            let mut m = motif_core::Morph::new(Vec::new());
                            m.amount = a.flatten().unwrap_or(0.0);
                            node.morph = Some(m);
                            if let Some(v) = amount {
                                record(&mut self.scene, Prop::Morph, v, None);
                            }
                            morph = Some(ids);
                        }
                    }
                }
                "fluid" | "flow" if n.kind.is_container() => self.err(p.key_span, format!("«{}» бывает у фигур: жидкость заполняет контур", p.key)),
                "fluid" => {
                    let mut f = motif_core::Fluid::default();
                    match if p.values.is_empty() { Some(f.visc) } else { num(0) } {
                        Some(v) if (0.0..=1.0).contains(&v) => {
                            f.visc = v;
                            fluid = Some(f);
                        }
                        _ => self.err(p.key_span, "«fluid» — вязкость от 0 (вода) до 1 (почти не течёт): fluid 0.1"),
                    }
                }
                "flow" => match num(0) {
                    Some(v) if v > 0.0 => flow = Some((v, p.key_span)),
                    _ => self.err(p.key_span, "«flow» — капель в секунду из фигуры, больше 0: flow 60"),
                },
                "roll" => {
                    let d = motif_core::Roll::default();
                    let at = |i: usize, def: f64| if p.values.len() <= i { Some(def) } else { num(i) };
                    match (at(0, d.friction), at(1, d.damp)) {
                        (Some(friction), Some(damp)) if (0.0..=1.0).contains(&friction) && (0.0..=1.0).contains(&damp) => {
                            roll = Some((motif_core::Roll { friction, damp, ..d }, p.key_span));
                        }
                        _ => self.err(p.key_span, "«roll» — сцепление с шаром от 0 до 1 (1 — вращается вместе с ним) и затухание от 0 до 1: roll 0.3 0.05"),
                    }
                }
                "pull" | "fan" => match num(0) {
                    Some(v) => {
                        let f = if p.key == "pull" { &mut node.pull } else { &mut node.fan };
                        let d = if p.key == "pull" { motif_core::Field::pull() } else { motif_core::Field::fan() };
                        f.get_or_insert(d).strength = v;
                    }
                    None => self.err(p.key_span, format!("«{}» — сила, ускорение в единицах артборда за секунду²: {} 2000", p.key, p.key)),
                },
                "range" => match num(0) {
                    Some(v) if v > 0.0 => range = Some((v, p.key_span)),
                    _ => self.err(p.key_span, "«range» — докуда достаёт притяжение или вентилятор, больше 0: range 300"),
                },
                "cone" => match num(0) {
                    Some(v) if v > 0.0 && v <= 360.0 => cone = Some((v, p.key_span)),
                    _ => self.err(p.key_span, "«cone» — ширина струи вентилятора в градусах, до 360: cone 40"),
                },
                "weight" => match num(0) {
                    Some(v) => node.weight = Some(v),
                    None => self.err(p.key_span, "«weight» — вес для гравитации сцены: 1 обычный, 0 невесомый, 2 вдвое тяжелее"),
                },
                "sail" => match num(0) {
                    Some(v) if v >= 0.0 => node.sail = Some(v),
                    _ => self.err(p.key_span, "«sail» — сколько ветра ловит объект: 1 обычно, 0 не замечает ветра"),
                },
                "solid" => node.solid = true,
                "socket" => node.socket = true,
                "area" if n.kind.is_container() || n.kind == ShapeKind::Bone => {
                    self.err(p.key_span, "area — у фигуры: прямоугольник, эллипс или контур, который игра читает как область")
                }
                "area" => node.area = true,
                "ui" => {
                    node.ui = true;
                    role_span = Some(p.key_span);
                    if let Some(v) = p.values.first() {
                        match &v.kind {
                            ValueKind::Ref(w) if motif_core::UiRole::from_keyword(w).is_some() => {
                                node.ui_role = motif_core::UiRole::from_keyword(w).unwrap_or_default();
                            }
                            _ => self.err(v.span, "чем станет деталь в Godot: ui button, panel, progress, check, switch, slider, scroll, label, input или option"),
                        }
                    }
                }
                "part" => match &p.values[0].kind {
                    ValueKind::Ref(w) if motif_core::UiPart::from_keyword(w).is_some() => {
                        node.part = motif_core::UiPart::from_keyword(w);
                        part_span = Some(p.key_span);
                    }
                    _ => self.err(p.values[0].span, "роль детали: part background, fill, unchecked, checked, track, grabber, arrow или text"),
                },
                "dial" => {
                    dial_span = Some(p.key_span);
                    for (k, v) in p.values.iter().enumerate() {
                        match (&v.kind, num(k)) {
                            (ValueKind::Ref(w), _) if motif_core::DialDrag::from_keyword(w).is_some() => {
                                node.dial.drag = motif_core::DialDrag::from_keyword(w).unwrap_or_default();
                            }
                            (_, Some(a)) if a > 0.0 && a <= 360.0 => {
                                node.dial.arc = a;
                                if node.dial.drag == motif_core::DialDrag::Auto {
                                    node.dial.drag = motif_core::DialDrag::Turn;
                                }
                            }
                            _ => self.err(v.span, "как тянуть слайдер: dial across (вбок), dial up (вверх) или dial turn 300 (по кругу, дуга в градусах)"),
                        }
                    }
                }
                "value" => match num(0) {
                    Some(v) if (0.0..=1.0).contains(&v) => {
                        node.dial.value = v;
                        dial_span.get_or_insert(p.key_span);
                    }
                    _ => self.err(p.key_span, "value — где стоит слайдер с анимацией Value: от 0 до 1"),
                },
                "radio" => match &p.values[0].kind {
                    ValueKind::Ref(w) => {
                        node.radio = Some(w.clone());
                        radio_span = Some(p.key_span);
                    }
                    _ => self.err(p.values[0].span, "radio — имя группы радио-кнопок, одним словом: radio difficulty"),
                },
                "locked" => node.locked = true,
                "rough" | "boil" | "hatch" | "grain" | "bands" | "seed" if n.kind.is_container() => {
                    self.err(p.key_span, format!("«{}» бывает у фигур: кисть рисует контур", p.key))
                }
                "rough" => match (num(0), if p.values.len() > 1 { num(1) } else { Some(0.0) }) {
                    (Some(a), Some(w)) if a >= 0.0 && w >= 0.0 => {
                        node.brush.rough = a;
                        node.brush.wave = w;
                        record(&mut self.scene, Prop::Rough, &p.values[0], None);
                    }
                    _ => self.err(p.key_span, "rough — насколько контур гуляет от руки, и длина одной волны: rough 3, rough 3 40"),
                },
                "boil" => match num(0) {
                    Some(f) if f >= 0.0 => node.brush.boil = f,
                    _ => self.err(p.key_span, "boil — сколько раз в секунду линия перерисовывается заново: boil 8"),
                },
                "seed" => match num(0) {
                    Some(s) if s >= 0.0 && s.fract() == 0.0 => node.brush.seed = Some(s as u32),
                    _ => self.err(p.key_span, "seed — целое число от 0: другой seed — другой рисунок той же кисти"),
                },
                "bands" => match num(0) {
                    Some(b) if (1.0..=64.0).contains(&b) && b.fract() == 0.0 => node.brush.bands = b as u32,
                    _ => self.err(p.key_span, "bands — сколько ступеней у света и градиентов, от 1 до 64: bands 3"),
                },
                "hatch" => {
                    let cross = p.values.iter().any(|v| matches!(&v.kind, ValueKind::Ref(t) if t == "cross"));
                    let color = vals.iter().flatten().find_map(|v| if let Value::Color(c) = v { Some(*c) } else { None });
                    let nums: Vec<f64> = vals.iter().flatten().filter_map(|v| v.as_num()).collect();
                    let rest = p.values.len() - usize::from(cross) - usize::from(color.is_some());
                    match nums[..] {
                        [angle, gap, ..] if rest == nums.len() && nums.len() <= 3 && gap > 0.0 && nums.get(2).is_none_or(|w| *w > 0.0) => {
                            node.brush.hatch = Some(motif_core::Hatch { angle, gap, width: nums.get(2).copied().unwrap_or(1.0), color, cross });
                        }
                        _ => self.err(p.key_span, "hatch — штриховка: угол, шаг, толщина, цвет и cross для второго слоя: hatch 45 6, hatch 30 5 1.5 #2a2e39 cross"),
                    }
                }
                "grain" => {
                    let color = vals.iter().flatten().find_map(|v| if let Value::Color(c) = v { Some(*c) } else { None });
                    let nums: Vec<f64> = vals.iter().flatten().filter_map(|v| v.as_num()).collect();
                    match nums[..] {
                        [d, ..] if nums.len() + usize::from(color.is_some()) == p.values.len() && nums.len() <= 2 && d > 0.0 && d <= 1.0 && nums.get(1).is_none_or(|s| *s > 0.0) => {
                            node.brush.grain = Some(motif_core::Grain { density: d, size: nums.get(1).copied().unwrap_or(2.0), color });
                        }
                        _ => self.err(p.key_span, "grain — зерно: доля точек от 0 до 1, размер точки, цвет: grain 0.2, grain 0.3 3 #2a2e39"),
                    }
                }
                "slice" => match (p.values.len(), num(0), num(1), num(2), num(3)) {
                    (1, Some(a), ..) if a >= 0.0 => node.slice = Some([a; 4]),
                    (2, Some(x), Some(y), ..) if x >= 0.0 && y >= 0.0 => node.slice = Some([x, y, x, y]),
                    (4, Some(l), Some(t), Some(r), Some(b)) if [l, t, r, b].iter().all(|v| *v >= 0.0) => node.slice = Some([l, t, r, b]),
                    _ => self.err(p.key_span, "slice — поля 9-slice, которые не растягиваются: slice 16, slice 16 12 (по бокам, сверху-снизу), slice 16 12 16 20 (слева, сверху, справа, снизу)"),
                },
                // Taken above, before the object's own properties.
                "style" | "no" => {}
                "hidden" => node.visible = false,
                "evenodd" => node.even_odd = true,
                "stack" | "gap" | "pad" if n.kind != ShapeKind::Group => {
                    self.err(p.key_span, format!("«{}» бывает у group: группа выстраивает объекты в ряд или столбик", p.key))
                }
                "stack" => {
                    let word = |i: usize| match p.values.get(i).map(|v| &v.kind) {
                        Some(ValueKind::Ref(w)) => Some(w.as_str()),
                        _ => None,
                    };
                    let dir = word(0).and_then(motif_core::StackDir::from_keyword);
                    let align = match word(1) {
                        None if p.values.len() < 2 => Some(motif_core::StackAlign::Center),
                        w => w.and_then(motif_core::StackAlign::from_keyword),
                    };
                    match (dir, align) {
                        (Some(dir), Some(align)) => {
                            let s = node.stack.get_or_insert(motif_core::Stack::new(dir));
                            (s.dir, s.align) = (dir, align);
                        }
                        _ => self.err(p.key_span, "stack row или stack column, и выравнивание поперёк: start, center (по умолчанию) или end — stack column start"),
                    }
                }
                "gap" | "pad" => match num(0) {
                    Some(v) if v >= 0.0 => {
                        let s = node.stack.get_or_insert(motif_core::Stack::new(motif_core::StackDir::Column));
                        if p.key == "gap" { s.gap = v } else { s.pad = v }
                    }
                    _ => self.err(p.key_span, format!("«{}» — отступ в стеке, число от 0: {} 8", p.key, p.key)),
                },
                "fit" => node.fit = true,
                "anchor" => {
                    let (mut h, mut v) = (None, None);
                    let mut ok = true;
                    for val in &p.values {
                        match &val.kind {
                            ValueKind::Ref(w) => match motif_core::anchor_word(w) {
                                Some((a, b)) if (a.is_none() || h.is_none()) && (b.is_none() || v.is_none()) => {
                                    h = h.or(a);
                                    v = v.or(b);
                                }
                                _ => ok = false,
                            },
                            _ => ok = false,
                        }
                    }
                    if ok {
                        node.anchor = Some((h.unwrap_or(0.0), v.unwrap_or(0.0)));
                    } else {
                        self.err(p.key_span, "anchor — от какого края считать at: left, center, right и top, middle, bottom — anchor right bottom");
                    }
                }
                "repeat" => {
                    if n.kind != ShapeKind::Group {
                        self.err(p.key_span, "repeat бывает у group: группа показывает то, что в ней лежит, несколько раз — group row repeat grid 4 1 step 40 0 { … }");
                        continue;
                    }
                    // Written with plain numbers: the words of the repeat are not names, even
                    // when a `let` is called the same.
                    let mirror = matches!(p.values.first().map(|v| &v.kind), Some(ValueKind::Ref(k)) if k == "mirror");
                    let word = |name: &str| crate::parser::REPEAT_WORDS.contains(&name) || (mirror && matches!(name, "x" | "y"));
                    // The colour after `vary-fill` may be a name of the palette: it is kept as written.
                    let colour = |k: usize| k > 0 && matches!(&p.values[k - 1].kind, ValueKind::Ref(w) if w == "vary-fill");
                    let plain = p.values.iter().enumerate().skip(1).all(|(k, v)| {
                        !matches!(v.kind, ValueKind::Expr(_)) && (colour(k) || !matches!(&v.kind, ValueKind::Ref(name) if !word(name) && self.vars.contains_key(name)))
                    });
                    repeat = self.repeat_kind(p).map(|(kind, vary)| (kind, vary, plain && !generated, p.key_span));
                }
                "clip" => {
                    if n.kind != ShapeKind::Group {
                        self.err(p.key_span, "маска clip бывает только у group: первый объект группы обрезает остальные");
                        continue;
                    }
                    node.clip = true;
                }
                "combine" => {
                    if n.kind != ShapeKind::Group {
                        self.err(p.key_span, "операция combine бывает только у group: фигуры группы складываются в один контур");
                        continue;
                    }
                    let op = match &p.values[0].kind {
                        ValueKind::Ref(w) => motif_core::CombineOp::from_keyword(w),
                        _ => None,
                    };
                    match op {
                        Some(op) => node.combine = Some(op),
                        None => self.err(p.key_span, "combine — как сложить фигуры группы: union, subtract (нижняя минус верхние), intersect или exclude — combine subtract"),
                    }
                }
                "gradient" | "stroke-gradient" => {
                    let stroke = p.key == "stroke-gradient";
                    let span = Span::new(p.values[0].span.start, p.values[p.values.len() - 1].span.end);
                    // One word that is not a kind is the name of a gradient of the palette.
                    let named = match &p.values[..] {
                        [ValueAst { kind: ValueKind::Ref(name), .. }] if name != "linear" && name != "radial" => Some(name.clone()),
                        _ => None,
                    };
                    let (gradient, stops) = match &named {
                        Some(name) => match self.gradients.get(name) {
                            Some(found) => found.clone(),
                            None => {
                                let known: Vec<&str> = self.scene.gradients.iter().map(|g| g.name.as_str()).collect();
                                let hint = if known.is_empty() {
                                    format!("градиент палитры пишется выше объекта: let {name} = linear 90 #6fb8ff #ffffff")
                                } else {
                                    format!("есть: {}", known.join(", "))
                                };
                                self.err(p.values[0].span, format!("нет градиента «{name}» в палитре: {hint}"));
                                continue;
                            }
                        },
                        None => match self.gradient_of(&p.values, p.key_span, &p.key) {
                            Some(found) => found,
                            None => continue,
                        },
                    };
                    if self.paint_seen.insert(span.start) {
                        self.scene.gradient_sites.push(crate::GradientSite { span, gradient: gradient.clone(), name: named.clone() });
                    }
                    match named {
                        Some(name) => self.scene.gradient_names.insert((id.clone(), stroke), name),
                        None => self.scene.gradient_names.remove(&(id.clone(), stroke)),
                    };
                    self.scene.gradient_refs.insert((id.clone(), stroke), stops);
                    let g = Some(gradient);
                    if p.key == "gradient" {
                        node.gradient = g;
                    } else {
                        node.stroke_gradient = g;
                        // Without `stroke … width` the gradient stroke is 2 wide.
                        if node.stroke_width <= 0.0 {
                            node.stroke_width = 2.0;
                        }
                    }
                }
                "d" => {
                    let ValueKind::Path(data) = &p.values[0].kind else { continue };
                    if n.kind != ShapeKind::Path {
                        self.err(p.key_span, "контур d бывает только у path");
                        continue;
                    }
                    match motif_core::kurbo::BezPath::from_svg(data) {
                        Ok(path) => {
                            let bb = path.bounding_box();
                            node.width = bb.width();
                            node.height = bb.height();
                            node.geometry = path;
                            if !generated {
                                self.scene.path_sources.insert(id.clone(), p.values[0].span);
                            }
                        }
                        Err(e) => self.err(p.values[0].span, format!("не удалось прочитать контур: {e}")),
                    }
                }
                "content" | "font" | "align" | "line-height" if n.kind != ShapeKind::Text => {
                    self.err(p.key_span, format!("«{}» бывает только у text", p.key));
                }
                "content" => {
                    if let ValueKind::Path(s) = &p.values[0].kind {
                        content = crate::content::decode_content(s);
                    }
                }
                "font" => {
                    font = match &p.values[0].kind {
                        ValueKind::Path(file) => Some(file.clone()),
                        ValueKind::Ref(w) if w == "bold" || w == "regular" => Some(w.clone()),
                        _ => {
                            self.err(p.values[0].span, "шрифт: font \"файл.ttf\", font bold или font regular");
                            continue;
                        }
                    }
                }
                "align" => match &p.values[0].kind {
                    ValueKind::Ref(w) if motif_core::TextAlign::from_keyword(w).is_some() => {
                        node.text_style.align = motif_core::TextAlign::from_keyword(w).unwrap_or_default();
                    }
                    _ => self.err(p.values[0].span, "выравнивание: align left, center или right"),
                },
                "line-height" => match num(0) {
                    Some(v) if v > 0.0 => node.text_style.line_height = v,
                    _ => bad(self),
                },
                "outline" => {
                    let mut out = Vec::new();
                    for pair in vals.chunks(2) {
                        match pair {
                            [Some(Value::Color(c)), Some(Value::Num(w))] if *w > 0.0 => out.push((*c, *w)),
                            _ => {
                                out.clear();
                                break;
                            }
                        }
                    }
                    if out.is_empty() {
                        self.err(p.key_span, "обводки слоями: outline #цвет толщина [#цвет толщина …], например outline #1b1d24 12 #ffffff 6");
                        continue;
                    }
                    out.sort_by(|a, b| b.1.total_cmp(&a.1));
                    node.outlines = out;
                }
                key => {
                    let prop = match key {
                        "font-size" => Prop::FontSize,
                        "letter-spacing" => Prop::LetterSpacing,
                        "reveal" => Prop::Reveal,
                        "wave" => Prop::Wave,
                        "phase" => Prop::Phase,
                        "blur" => Prop::Blur,
                        "elevation" => Prop::Elevation,
                        "lat" => Prop::Lat,
                        "lon" => Prop::Lon,
                        "alt" => Prop::Alt,
                        "yaw" => Prop::Yaw,
                        "pitch" => Prop::Pitch,
                        "r" => Prop::Radius,
                        "rot" => Prop::Rotation,
                        "opacity" => Prop::Opacity,
                        "points" => Prop::Points,
                        _ => Prop::Inner,
                    };
                    match num(0) {
                        Some(v) => {
                            node.set(prop, Value::Num(v));
                            record(&mut self.scene, prop, &p.values[0], None);
                        }
                        None => bad(self),
                    }
                }
            }
        }
        for (prop, v) in warps {
            if matches!(prop, Prop::WarpX(_) | Prop::WarpY(_)) && node.lattice.is_none() {
                self.err(n.span, "warp требует сетки deform на этой группе");
            }
            if prop == Prop::Contour && node.forms.is_none() {
                self.err(n.span, "contour требует forms на этом контуре");
            }
            node.set(prop, Value::Num(v));
        }
        if n.kind == ShapeKind::Text {
            // The font file of a text that an included file gives lies by that file.
            let loaded = match self.scene.included(n.span) {
                Some(site) => {
                    let mut dirs: Vec<&std::path::Path> = site.files.iter().filter_map(|f| f.parent()).collect();
                    dirs.dedup();
                    let mut found = crate::fonts::load(font.as_deref(), self.base.as_deref());
                    for dir in dirs {
                        if found.is_ok() {
                            break;
                        }
                        found = crate::fonts::load(font.as_deref(), Some(dir)).or(found);
                    }
                    found
                }
                None => crate::fonts::load(font.as_deref(), self.base.as_deref()),
            };
            match loaded.clone().and_then(|bytes| motif_core::TextShape::new(&content, &bytes)) {
                Ok(mut shape) => {
                    if let Ok(data) = loaded {
                        shape.font = Some(motif_core::FontFile { name: crate::fonts::file_name(font.as_deref()), data });
                    }
                    let b = shape.bounds(&node.text_style);
                    (node.width, node.height) = (b.width(), b.height());
                    node.text = Some(std::sync::Arc::new(shape));
                }
                Err(e) => self.err(n.id_span, e),
            }
        }
        let index = self.scene.doc.nodes.len();
        if let Some((target, span)) = ik {
            node.ik = Some(motif_core::Ik { target: format!("{}{target}", self.prefix), chain, flip });
            self.rig_refs.push((index, format!("{}{target}", self.prefix), span));
        }
        if let Some(span) = emit_only.filter(|_| !has_emit) {
            self.err(span, "это настройка частиц: сначала сделайте фигуру источником, emit 30");
        }
        if let Some(span) = rope_only.filter(|_| rope.is_none()) {
            self.err(span, "это настройка верёвки или ткани: сначала сделайте фигуру верёвкой (rope) или тканью (cloth)");
        }
        if let Some(r) = rope.as_mut() {
            if let Some(pins) = pins {
                if let Some(bad) = pins.iter().find(|p| p.of_rope() == r.cloth) {
                    let what = if r.cloth {
                        "у ткани закрепляют края и углы: top, bottom, left, right, top-left…"
                    } else {
                        "у верёвки закрепляют концы: start, end"
                    };
                    self.err(n.id_span, format!("pin {}: {what}", bad.word()));
                }
                r.pins = pins;
            }
            if let Some(w) = wind {
                r.wind = w;
            }
            if r.cloth && !ties.is_empty() {
                self.err(n.id_span, "tie держит концы верёвки, у ткани их нет: закрепите край, pin top");
            }
        }
        node.tie = ties.iter().map(|(t, _)| format!("{}{t}", self.prefix)).collect();
        self.rope_refs.extend(ties.into_iter().map(|(t, span)| (index, format!("{}{t}", self.prefix), span, false)));
        if let Some((r, f, span)) = hang {
            node.hang = Some((format!("{}{r}", self.prefix), f));
            self.rope_refs.push((index, format!("{}{r}", self.prefix), span, true));
        }
        if let Some((r, span)) = links {
            node.links = Some(format!("{}{r}", self.prefix));
            self.rope_refs.push((index, format!("{}{r}", self.prefix), span, true));
        }
        if let Some((r, span)) = range {
            if node.pull.is_none() && node.fan.is_none() {
                self.err(span, "«range» бывает у притяжения (pull) и вентилятора (fan)");
            }
            for f in [&mut node.pull, &mut node.fan].into_iter().flatten() {
                f.range = r;
            }
        }
        if let Some((c, span)) = cone {
            match &mut node.fan {
                Some(f) => f.cone = c,
                None => self.err(span, "«cone» бывает у вентилятора: fan 600 cone 40"),
            }
        }
        if let Some(span) = gravity_span.filter(|_| n.kind.is_container() && roll.is_none()) {
            self.err(span, "«gravity» бывает у фигур: мягких тел, верёвок, жидкостей, источников частиц — и у всего, что катится по шару (roll)");
        }
        if let Some((v, span)) = flow {
            match fluid.as_mut() {
                Some(f) => f.flow = v,
                None => self.err(span, "flow льёт жидкость: сначала сделайте фигуру жидкостью, fluid"),
            }
        }
        if has_emit {
            if let Some(g) = gravity {
                emit.as_mut().unwrap().gravity = g;
            }
            node.emit = emit;
        } else if let (Some(g), Some(r)) = (gravity, rope.as_mut()) {
            r.gravity = g;
        } else if let (Some(g), Some(f)) = (gravity, fluid.as_mut()) {
            f.gravity = g;
        } else if let (Some(g), Some((r, _))) = (gravity, roll.as_mut()) {
            r.gravity = g;
        } else if let Some(g) = gravity {
            soft.get_or_insert_with(motif_core::Soft::default).gravity = g;
        }
        node.soft = soft;
        node.rope = rope;
        node.fluid = fluid;
        if let Some((r, span)) = roll {
            if on.is_none() {
                self.err(span, "roll катит объект по шару: нужен ещё on шар");
            }
            node.roll = Some(r);
        }
        if let Some(ids) = morph
            && let Some(m) = &mut node.morph
        {
            m.targets = ids.iter().map(|(t, _)| format!("{}{t}", self.prefix)).collect();
            self.morph_refs.extend(ids.into_iter().map(|(t, span)| (index, format!("{}{t}", self.prefix), span)));
        }
        if let Some((links, spans, key_span)) = marks {
            if node.morph.is_none() && node.forms.is_none() {
                self.err(key_span, "match — метки перетекания: нужны morph или forms у этой фигуры");
            } else {
                node.morph_links = links;
                self.match_refs.push((index, spans));
            }
        }
        if let Some(span) = part_span {
            self.part_refs.push((index, span));
        }
        if let Some(span) = role_span {
            self.role_refs.push((index, span));
        }
        if let Some(span) = dial_span
            && !(node.ui && node.ui_role == motif_core::UiRole::Slider)
        {
            self.err(span, "dial и value — у слайдера, который рисует анимация Value: ui slider dial turn");
        }
        if let Some(span) = radio_span
            && !(node.ui && node.ui_role == motif_core::UiRole::Check)
        {
            self.err(span, "radio — у флажка: ui check radio difficulty");
        }
        if let Some((ball, span)) = on {
            node.on = Some(format!("{}{ball}", self.prefix));
            self.ball_refs.push((index, format!("{}{ball}", self.prefix), span));
        } else if node.wrap {
            self.err(n.id_span, "wrap кладёт фигуру на шар: нужен ещё on шар");
        }
        if let Some(bones) = skin {
            let ids = bones.iter().map(|(b, _)| format!("{}{b}", self.prefix)).collect();
            node.skin = Some(motif_core::Skin { sharp, ..motif_core::Skin::new(ids) });
            self.rig_refs.extend(bones.into_iter().map(|(b, span)| (index, format!("{}{b}", self.prefix), span)));
        }
        if let Some((kind, _, _, span)) = &repeat {
            let with = if node.clip {
                Some("clip: маска обрезает то, что лежит в группе, а повтор поставил бы рядом ещё объекты. Положите группу с маской внутрь повтора")
            } else if node.stack.is_some() {
                Some("stack: повтор сам расставляет то, что в нём лежит. Положите стек внутрь повтора или повтор внутрь стека")
            } else if node.combine.is_some() {
                Some("combine: положите группу, которая складывает фигуры, внутрь повтора")
            } else {
                None
            };
            if let Some(with) = with {
                self.err(*span, format!("repeat не бывает вместе с {with}"));
                repeat = None;
            } else if matches!(kind, RepeatKind::Along { .. })
                && let Some(p) = n.props.iter().find(|p| crate::repeat::PLACED.contains(&p.key.as_str()))
            {
                self.err(p.key_span, format!("место и поворот повтора вдоль контура задаёт сам контур: уберите «{}» со строки группы", p.key));
            }
        }
        self.scene.doc.nodes.push(node);
        self.scene.sites.insert(
            id.clone(),
            NodeSite {
                insert_at: n.insert_at,
                generated,
                line: self.line_ends.partition_point(|&end| end < n.id_span.start) + 1,
                span: n.span,
                id_span: n.id_span,
                name_span: n.name_span,
            },
        );
        self.stmts(&n.children, Some(index), generated);
        if let Some((kind, vary, editable, span)) = repeat {
            self.repeats(n, index, kind, vary, editable, span);
        }
        Some(index)
    }

    /// Reads `repeat grid 4 2 step 40 30` and the like: the kind, how many, then the words of
    /// the repeat with their numbers, in the order the parser took them. The words `vary-…`
    /// among them say how the repeats differ from the written one.
    fn repeat_kind(&mut self, p: &crate::parser::PropAst) -> Option<(RepeatKind, Vary)> {
        use crate::repeat::MAX;
        let ValueKind::Ref(kind) = &p.values.first()?.kind else { return None };
        let mut at = 1;
        let mut path = String::new();
        if kind == "along" {
            let ValueKind::Path(id) = &p.values.get(1)?.kind else { return None };
            path.clone_from(id);
            at = 2;
        }
        // A mirror: the lines it reflects in, left to right when none is named.
        let mut axes = (false, false);
        if kind == "mirror" {
            while let Some(ValueKind::Ref(axis)) = p.values.get(at).map(|v| &v.kind) {
                match axis.as_str() {
                    "x" => axes.0 = true,
                    "y" => axes.1 = true,
                    _ => break,
                }
                at += 1;
            }
        }
        let mut counts: Vec<u32> = Vec::new();
        let wanted = match kind.as_str() {
            "grid" => 2,
            "mirror" => 0,
            _ => 1,
        };
        for _ in 0..wanted {
            let v = p.values.get(at)?;
            at += 1;
            match self.value(v)?.as_num() {
                Some(c) if c.fract() == 0.0 && (1.0..=f64::from(MAX)).contains(&c) => counts.push(c as u32),
                _ => {
                    self.err(v.span, format!("число повторов — целое от 1 до {MAX}"));
                    return None;
                }
            }
        }
        let (mut step, mut arc, mut offset, mut upright, mut mirror) = (None, None, None, false, false);
        let mut vary = Vary::default();
        let mut varies: Option<Span> = None;
        while let Some(word) = p.values.get(at) {
            at += 1;
            let ValueKind::Ref(name) = &word.kind else { return None };
            let (least, most) = crate::parser::repeat_word_arity(name);
            let mut nums: Vec<f64> = Vec::new();
            let mut colour = None;
            for k in 0..most {
                let Some(v) = p.values.get(at) else { break };
                if k >= least && matches!(&v.kind, ValueKind::Ref(w) if crate::parser::REPEAT_WORDS.contains(&w.as_str())) {
                    break;
                }
                at += 1;
                if name == "vary-fill" && k == 0 {
                    match self.value(v)? {
                        Value::Color(c) => colour = Some((self.src[v.span.start..v.span.end].to_string(), c)),
                        _ => {
                            self.err(v.span, "после vary-fill нужен цвет, с которым смешиваются заливки повторов, и доля от 0 до 1: vary-fill #c0392b 0.4");
                            return None;
                        }
                    }
                    continue;
                }
                match self.value(v)?.as_num() {
                    Some(n) if n.is_finite() => nums.push(n),
                    _ => {
                        self.err(v.span, format!("после «{name}» нужно число"));
                        return None;
                    }
                }
            }
            // A word of another kind of repeat is a mistake, not something to pass over.
            let fits = match name.as_str() {
                "step" => kind == "grid",
                "arc" => kind == "circle",
                "offset" => kind == "along",
                "mirror" => kind == "circle",
                w if w.starts_with("vary-") => true,
                _ => kind == "circle" || kind == "along",
            };
            if !fits {
                let why = match name.as_str() {
                    "step" => "step — шаг сетки, он бывает у repeat grid: repeat grid 4 2 step 40 30",
                    "arc" => "arc — часть круга, она бывает у repeat circle: repeat circle 5 arc 90",
                    "offset" => "offset — отступ от контура внутрь, он бывает у repeat along: repeat along frame 12 offset 8",
                    "mirror" => {
                        "слово mirror после числа бывает у repeat circle: repeat circle 6 mirror отражает каждый повтор круга. Зеркало само по себе — repeat mirror x"
                    }
                    _ => "upright держит прямо повторы по кругу и вдоль контура: в сетке и в зеркале они и так не поворачиваются",
                };
                self.err(word.span, why);
                return None;
            }
            if name.starts_with("vary-") {
                varies.get_or_insert(word.span);
            }
            // What a word of the variation may be: the message says it and gives an example.
            let refuse = |this: &mut Self, why: &str| {
                this.err(word.span, why);
                None::<()>
            };
            match name.as_str() {
                "step" => step = Some((nums[0], nums.get(1).copied().unwrap_or(nums[0]))),
                "arc" => arc = Some((nums[0], word.span)),
                "offset" => offset = Some(nums[0]),
                "mirror" => mirror = true,
                "vary-at" => {
                    let (x, y) = (nums[0], nums.get(1).copied().unwrap_or(nums[0]));
                    if x < 0.0 || y < 0.0 {
                        refuse(self, "vary-at — на сколько самое большее сдвигать повторы в каждую сторону, числа не меньше 0: vary-at 3 2")?;
                    }
                    vary.at = (x, y);
                }
                "vary-rot" => {
                    if !(0.0..=180.0).contains(&nums[0]) {
                        refuse(self, "vary-rot — на сколько градусов самое большее поворачивать повторы в каждую сторону, от 0 до 180: vary-rot 15")?;
                    }
                    vary.rot = nums[0];
                }
                "vary-scale" => {
                    if !(0.0..=Vary::MAX_SCALE).contains(&nums[0]) {
                        refuse(self, "vary-scale — доля, на которую повторы бывают больше и меньше, от 0 до 0.95: vary-scale 0.2 даёт от 0.8 до 1.2 размера")?;
                    }
                    vary.scale = nums[0];
                }
                "vary-fill" => {
                    let (Some((text, color)), Some(&amount)) = (colour, nums.first()) else { return None };
                    if !(0.0..=1.0).contains(&amount) {
                        refuse(self, "после цвета у vary-fill пишется доля от 0 до 1, сколько его самое большее подмешать: vary-fill #c0392b 0.4")?;
                    }
                    vary.fill = Some(VaryFill { text, color, amount });
                }
                "vary-seed" => {
                    if nums[0].fract() != 0.0 || !(0.0..=f64::from(Vary::MAX_SEED)).contains(&nums[0]) {
                        refuse(self, "vary-seed — целое число от 0 до 999999, от которого считается разброс: vary-seed 7")?;
                    }
                    vary.seed = nums[0] as u32;
                }
                _ => upright = true,
            }
        }
        let kind = self.kind_of_repeat(p, kind, &counts, path, axes, (step, arc, offset, upright, mirror))?;
        if let Some(span) = varies.filter(|_| !kind.takes_vary()) {
            self.err(span, "разброс не пишется вместе с зеркалом: отражение должно сойтись со своей половиной. Уберите слова vary-… или mirror");
            return None;
        }
        Some((kind, vary))
    }

    /// The kind of a repeat from what its line says, checked.
    #[allow(clippy::type_complexity)]
    fn kind_of_repeat(
        &mut self,
        p: &crate::parser::PropAst,
        kind: &str,
        counts: &[u32],
        path: String,
        axes: (bool, bool),
        (step, arc, offset, upright, mirror): (Option<(f64, f64)>, Option<(f64, Span)>, Option<f64>, bool, bool),
    ) -> Option<RepeatKind> {
        use crate::repeat::MAX;
        match kind {
            "grid" => {
                let (cols, rows) = (counts[0], counts[1]);
                if u64::from(cols) * u64::from(rows) > u64::from(MAX) {
                    self.err(
                        p.key_span,
                        format!("в сетке {cols} на {rows} выходит {} повторов, а в одной группе их не больше {MAX}", u64::from(cols) * u64::from(rows)),
                    );
                    return None;
                }
                let Some(step) = step else {
                    self.err(p.key_span, "сетке нужен шаг, на сколько сдвигать повторы вправо и вниз: repeat grid 4 2 step 40 30");
                    return None;
                };
                Some(RepeatKind::Grid { cols, rows, step })
            }
            "circle" => {
                let arc = match arc {
                    Some((a, span)) if a == 0.0 || a.abs() > 360.0 => {
                        self.err(span, "arc — часть круга в градусах, от -360 до 360 и не 0: arc 90");
                        return None;
                    }
                    Some((a, _)) => a,
                    None => 360.0,
                };
                if upright && mirror {
                    self.err(p.key_span, "upright и mirror вместе не пишутся: отражённый повтор поворачивается вместе со своим, уберите одно из слов");
                    return None;
                }
                if mirror && counts[0] * 2 > MAX {
                    self.err(p.key_span, format!("с mirror выходит {} повторов, а в одной группе их не больше {MAX}", counts[0] * 2));
                    return None;
                }
                Some(RepeatKind::Circle { count: counts[0], arc, upright, mirror })
            }
            "mirror" => Some(match axes {
                (false, false) => RepeatKind::Mirror { x: true, y: false },
                (x, y) => RepeatKind::Mirror { x, y },
            }),
            _ => Some(RepeatKind::Along { path, count: counts[0], offset: offset.unwrap_or(0.0), upright }),
        }
    }

    /// Makes the repeats of the group `index` but the first, which is what its block says: a
    /// group for each, with the block read once more inside it under the id of that group.
    fn repeats(&mut self, n: &NodeAst, index: usize, kind: RepeatKind, vary: Vary, editable: bool, span: Span) {
        /// Past this many objects a scene is a mistake in a number, not a drawing.
        const MOST: usize = 200_000;
        let id = self.scene.doc.nodes[index].id.clone();
        // The middle of what is written: an upright repeat of a circle carries it around.
        let kids: Vec<usize> = self.scene.doc.children(index).collect();
        let anchor = if kids.is_empty() {
            Vec2::ZERO
        } else {
            kids.iter().map(|&k| Vec2::new(self.scene.doc.nodes[k].x, self.scene.doc.nodes[k].y)).fold(Vec2::ZERO, |a, b| a + b) / kids.len() as f64
        };
        let line = self.line_ends.partition_point(|&end| end < n.id_span.start) + 1;
        // A circle goes around the pivot of the group: each repeat turns around the same point.
        let pivot = self.scene.doc.nodes[index].pivot;
        // What a varied repeat turns and grows around: the middle of the written content. Along
        // an outline it is the point of the group, which stands on the outline.
        let middle = match kind {
            RepeatKind::Along { .. } => Vec2::ZERO,
            _ if vary.moves() => self.content_middle(index).unwrap_or(anchor),
            _ => anchor,
        };
        // What each repeat gets is counted from the seed of the line and the seed of the game.
        let counted = Vary { seed: vary.seed.wrapping_add(self.vary_seed), ..vary.clone() };
        self.scene.doc.varies |= !vary.is_none();
        let mut clones = Vec::new();
        for ((suffix, (x, y, rot)), flip) in kind.suffixes().into_iter().zip(kind.places(anchor, pivot)).zip(kind.flips()) {
            let clone = format!("{id}-{suffix}");
            if self.scene.sites.contains_key(&clone) {
                self.err(n.id_span, format!("id «{clone}» уже занят, а его берёт повтор группы «{id}»: назовите тот объект иначе"));
                break;
            }
            if self.scene.doc.nodes.len() > MOST {
                self.err(span, format!("повторы дают больше {MOST} объектов: уменьшите их число"));
                break;
            }
            let mut group = Node::new(clone.clone(), ShapeKind::Group);
            group.parent = Some(index);
            (group.x, group.y, group.rotation) = (x, y, rot);
            // A reflection is a scale of -1 around the pivot of the group, turned after it.
            (group.scale_x, group.scale_y) = (if flip.0 { -1.0 } else { 1.0 }, if flip.1 { -1.0 } else { 1.0 });
            if rot != 0.0 || flip != (false, false) {
                group.pivot = pivot;
            }
            // A varied repeat: moved along its own axes, then turned and scaled around its middle.
            let varied = counted.of(&suffix);
            if vary.moves() {
                // Along an outline the place and the turn are given when the outline is known.
                if !matches!(kind, RepeatKind::Along { .. }) {
                    let to = group.local_transform() * (middle + varied.at).to_point();
                    group.pivot = middle;
                    group.rotation = rot + varied.rot;
                    (group.x, group.y) = (to.x - middle.x, to.y - middle.y);
                }
                (group.scale_x, group.scale_y) = (varied.scale, varied.scale);
            }
            let at = self.scene.doc.nodes.len();
            self.scene.doc.nodes.push(group);
            self.scene
                .sites
                .insert(clone.clone(), NodeSite { insert_at: n.insert_at, generated: true, line, span: n.span, id_span: n.id_span, name_span: None });
            let outer = std::mem::replace(&mut self.prefix, format!("{clone}-"));
            self.stmts(&n.children, Some(at), true);
            self.prefix = outer;
            // The plain fills of the repeat take some of the colour of `vary-fill`, each keeping
            // how see-through it is.
            if let Some(fill) = vary.fill.as_ref().filter(|_| varied.tint > 0.0) {
                for node in &mut self.scene.doc.nodes[at + 1..] {
                    if let Some(own) = node.fill {
                        node.fill = Some(own.lerp(Color { a: own.a, ..fill.color }, varied.tint));
                    }
                }
            }
            // A reflection reaches a little over the line of the mirror, so that the halves do
            // not show a hairline between them. Every reflection of a mirror does; in a circle,
            // the reflection of each repeat.
            let axes = match kind {
                RepeatKind::Mirror { x, y } => Some((x, y)),
                RepeatKind::Circle { mirror: true, .. } if flip.0 => Some((true, false)),
                _ => None,
            };
            if let Some(axes) = axes {
                self.lap_over(at, pivot, axes);
            }
            clones.push(clone);
        }
        if let RepeatKind::Along { path, .. } = &kind {
            self.along_refs.push((id.clone(), path.clone(), self.prefix.clone(), span));
        }
        self.scene.repeats.insert(id, RepeatSite { kind, vary, clones, editable });
    }

    /// The middle of everything inside the group `index`, in its own space.
    fn content_middle(&self, index: usize) -> Option<Vec2> {
        let doc = &self.scene.doc;
        (index + 1..doc.nodes.len())
            .take_while(|&k| doc.is_inside(k, index))
            .filter_map(|k| {
                let node = &doc.nodes[k];
                let bounds = match &node.text {
                    Some(text) => text.bounds(&node.text_style),
                    None => node.path()?.bounding_box(),
                };
                let mut to_group = node.local_transform();
                let mut up = node.parent;
                while let Some(p) = up.filter(|&p| p != index) {
                    to_group = doc.nodes[p].local_transform() * to_group;
                    up = doc.nodes[p].parent;
                }
                Some(to_group.transform_rect_bbox(bounds))
            })
            .reduce(|a, b| a.union(b))
            .map(|r| r.center().to_vec2())
    }

    /// The open outlines inside the reflection `clone` that end on a line of its mirror are
    /// drawn past that line ([`crate::repeat::lap`]), each a step further than the one under it.
    /// What bones or a morph shape is left as it is: its points are counted.
    fn lap_over(&mut self, clone: usize, pivot: Vec2, axes: (bool, bool)) {
        use crate::repeat::{LAP, LAPS};
        let doc = &mut self.scene.doc;
        let mut lapped = 0;
        for k in clone + 1..doc.nodes.len() {
            let node = &doc.nodes[k];
            if node.kind != ShapeKind::Path || node.skin.is_some() || node.forms.is_some() || node.morph.is_some() {
                continue;
            }
            // Into the space of the reflection, where its content stands as the written one does.
            let mut to_group = node.local_transform();
            let mut up = node.parent;
            while let Some(p) = up.filter(|&p| p != clone) {
                to_group = doc.nodes[p].local_transform() * to_group;
                up = doc.nodes[p].parent;
            }
            let by = LAP * (lapped + 1).min(LAPS) as f64;
            if let Some(path) = crate::repeat::lap(&node.geometry, to_group, pivot.to_point(), axes, by) {
                doc.nodes[k].geometry = path;
                lapped += 1;
            }
        }
    }

    /// Puts the repeats that go along an outline in their places, once every object exists and
    /// `override` has had its say: the group at the first point, the others evenly after it.
    fn place_along(&mut self) {
        if self.along_refs.is_empty() {
            return;
        }
        // A stack gives its objects their places and sizes: the outline is read after that.
        self.scene.doc.layout();
        for (id, name, prefix, span) in std::mem::take(&mut self.along_refs) {
            let doc = &self.scene.doc;
            let Some(index) = doc.index_of(&id) else { continue };
            let Some(target) = doc.index_of(&format!("{prefix}{name}")).or_else(|| doc.index_of(&name)) else {
                self.err(span, format!("нет объекта «{name}»: после repeat along пишется id фигуры, вдоль контура которой идут повторы"));
                continue;
            };
            if target == index || doc.is_inside(target, index) {
                self.err(span, format!("«{name}» лежит в самом повторе: контур, вдоль которого идут повторы, должен быть снаружи"));
                continue;
            }
            let Some(path) = doc.nodes[target].path() else {
                self.err(span, format!("у «{name}» нет контура: повторы идут вдоль фигуры (rect, ellipse, path…), не вдоль группы или кости"));
                continue;
            };
            let Some(RepeatSite { kind: RepeatKind::Along { count, offset, upright, .. }, clones, vary, .. }) = self.scene.repeats.get(&id).cloned() else {
                continue;
            };
            // The outline as the parent of the group sees it.
            let to_parent = doc.nodes[index].parent.map_or(Affine::IDENTITY, |p| doc.world_transform(p).inverse()) * doc.world_transform(target);
            let points = crate::repeat::along(&(to_parent * path), count, offset);
            let Some(&(first, turn)) = points.first() else { continue };
            let turn = if upright { 0.0 } else { turn };
            let counted = Vary { seed: vary.seed.wrapping_add(self.vary_seed), ..vary };
            // What `override` moved by hand stays where it was put.
            let free = |scene: &Scene, id: &str, prop: Prop| !scene.sources.get(&(id.to_string(), prop)).is_some_and(|s| s.from_override);
            let put = |scene: &mut Scene, id: &str, x: f64, y: f64, rot: f64| {
                let Some(i) = scene.doc.index_of(id) else { return };
                for (prop, v) in [(Prop::X, x), (Prop::Y, y), (Prop::Rotation, rot)] {
                    if free(scene, id, prop) {
                        scene.doc.nodes[i].set(prop, Value::Num(v));
                    }
                }
            };
            put(&mut self.scene, &id, first.x, first.y, turn);
            let back = Affine::rotate(-turn.to_radians());
            for (clone, &(p, dir)) in clones.iter().zip(&points[1..]) {
                let at = back * (p - first).to_point();
                let rot = if upright { 0.0 } else { dir - turn };
                // A varied repeat moves along the outline and across it, and turns where it stands.
                let varied = counted.of(clone.strip_prefix(id.as_str()).map_or("", |s| s.trim_start_matches('-')));
                let at = at + (Affine::rotate(rot.to_radians()) * varied.at.to_point()).to_vec2();
                put(&mut self.scene, clone, at.x, at.y, rot + varied.rot);
            }
        }
    }

    /// Expands `{expr}` parts of an id.
    fn template(&mut self, raw: &str, span: Span) -> Option<String> {
        let mut out = String::new();
        let mut rest = raw;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let close = rest[open..].find('}')? + open;
            let v = match crate::expr::eval(&rest[open + 1..close], &|name| self.num_var(name)) {
                Ok(v) => v,
                Err(e) => {
                    self.err(span, e);
                    return None;
                }
            };
            out.push_str(&crate::fmt_num(v));
            rest = &rest[close + 1..];
        }
        out.push_str(rest);
        Some(out)
    }

    fn num_var(&self, name: &str) -> Option<f64> {
        match self.vars.get(name) {
            Some(Var::Num(v)) => Some(*v),
            _ => None,
        }
    }

    /// Notes a place where a color is written: a line of a loop or a symbol is read many times
    /// and noted once.
    fn note_color(&mut self, span: Span, color: Color, name: Option<&str>) {
        if self.paint_seen.insert(span.start) {
            self.scene.colors.push(crate::ColorSite { span, color, name: name.map(str::to_string), decl: false });
        }
    }

    /// The gradient written as `linear 90 #a #b` or `radial #a #b`, and the palette name of
    /// each of its colors. `word` is what the values follow, for the message.
    fn gradient_of(&mut self, values: &[ValueAst], at: Span, word: &str) -> Option<(motif_core::Gradient, Vec<Option<String>>)> {
        let radial = match &values[0].kind {
            ValueKind::Ref(k) if k == "linear" => false,
            ValueKind::Ref(k) if k == "radial" => true,
            _ => {
                self.err(values[0].span, format!("после {word} укажите linear или radial"));
                return None;
            }
        };
        let mut angle = 0.0;
        let mut colors = Vec::new();
        let mut stops = Vec::new();
        let mut ok = true;
        for (i, v) in values.iter().enumerate().skip(1) {
            match self.value(v) {
                Some(Value::Num(a)) if i == 1 && !radial => angle = a,
                Some(Value::Color(c)) => {
                    colors.push(c);
                    stops.push(match &v.kind {
                        ValueKind::Ref(name) => Some(name.clone()),
                        _ => None,
                    });
                }
                _ => ok = false,
            }
        }
        if !ok || colors.len() < 2 {
            self.err(at, format!("градиент: {word} linear 90 #цвет #цвет или {word} radial #цвет #цвет (от двух цветов)"));
            return None;
        }
        Some((motif_core::Gradient { radial, angle, colors }, stops))
    }

    fn value(&mut self, v: &ValueAst) -> Option<Value> {
        match &v.kind {
            ValueKind::Num(n) => Some(Value::Num(*n)),
            ValueKind::Color(c) => {
                self.note_color(v.span, *c, None);
                Some(Value::Color(*c))
            }
            ValueKind::None => Some(Value::None),
            ValueKind::Ref(name) => match self.vars.get(name).copied() {
                Some(Var::Num(n)) => Some(Value::Num(n)),
                Some(Var::Color(c)) => Some(Value::Color(c)),
                Some(Var::Swatch(c)) => {
                    self.note_color(v.span, c, Some(name));
                    Some(Value::Color(c))
                }
                None => {
                    self.err(v.span, format!("неизвестное имя «{name}»"));
                    None
                }
            },
            ValueKind::Path(_) => {
                self.err(v.span, "текст в кавычках пишется только после d, content и font");
                None
            }
            ValueKind::Expr(e) => match crate::expr::eval(e, &|name| self.num_var(name)) {
                Ok(n) => Some(Value::Num(n)),
                Err(msg) => {
                    self.err(v.span, msg);
                    None
                }
            },
        }
    }
}

/// The piece (`ui`) a node is a part of: its nearest ancestor with `ui`.
/// Records `uid` (the `id=…` written on its line) as the id of `name`. Fails when another name
/// of the same kind has it, or an event name already has another one.
pub(crate) fn give_id(
    ids: &mut motif_core::Ids,
    kind: motif_core::IdKind,
    owner: &str,
    name: &str,
    uid: &Option<(String, Span)>,
) -> Result<(), (Span, String)> {
    let Some((id, span)) = uid else { return Ok(()) };
    if let Some(other) = ids.name_of(kind, owner, id).filter(|other| *other != name) {
        return Err((*span, format!("id «{id}» уже у «{other}»: у каждого свой")));
    }
    if let Some(old) = ids.get(kind, owner, name).filter(|old| old != id) {
        return Err((*span, format!("у «{name}» уже id «{old}»: у строк одного события id один")));
    }
    ids.set(kind, owner, name, id);
    Ok(())
}

fn ui_owner(doc: &motif_core::Document, i: usize) -> Option<usize> {
    let mut up = doc.nodes[i].parent;
    while let Some(k) = up {
        if doc.nodes[k].ui {
            return Some(k);
        }
        up = doc.nodes[k].parent;
    }
    None
}

/// The objects of a symbol written `hidden`, by their ids inside it. Lines of loops are not
/// looked at: their ids are made when the loop runs.
fn hidden_parts(body: &[Stmt]) -> Vec<String> {
    let mut out = Vec::new();
    for s in body {
        if let Stmt::Node(n) = s {
            if n.props.iter().any(|p| p.key == "hidden") {
                out.push(n.id.clone());
            }
            out.extend(hidden_parts(&n.children));
        }
    }
    out
}
