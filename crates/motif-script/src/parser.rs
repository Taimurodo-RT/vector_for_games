//! Turns tokens into a statement tree that still knows where every value lives in the source.

use crate::lexer::{Tok, Token};
use crate::{ScriptError, Span};
use motif_core::{Color, ShapeKind};

#[derive(Clone, Debug, PartialEq)]
pub enum ValueKind {
    Num(f64),
    Color(Color),
    /// `none` paint.
    None,
    /// Reference to a `let` or loop variable.
    Ref(String),
    /// Inline expression `{...}`.
    Expr(String),
    /// SVG path data of `d "M 0 0 L 10 0 Z"`.
    Path(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ValueAst {
    pub kind: ValueKind,
    pub span: Span,
}

impl ValueAst {
    pub fn is_literal(&self) -> bool {
        matches!(self.kind, ValueKind::Num(_) | ValueKind::Color(_) | ValueKind::None)
    }
}

/// One line of a theme: `paper = #1b1d24`, `sunset = linear 90 #33205e #1b1d24` or
/// `style card fill paper stroke ink 2`.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeEntryAst {
    pub name: String,
    pub name_span: Span,
    /// From the first word of the line to its last value.
    pub span: Span,
    pub value: ThemeValueAst,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ThemeValueAst {
    /// A color or a number, as after `let name =`.
    Value(ValueAst),
    /// A gradient of the palette, as after `let name =`.
    Gradient(Vec<ValueAst>),
    /// The whole line of a style.
    Style { props: Vec<PropAst>, insert_at: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PropAst {
    pub key: String,
    pub key_span: Span,
    pub values: Vec<ValueAst>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NodeAst {
    pub kind: ShapeKind,
    /// Id, possibly templated (`coin{i}`).
    pub id: String,
    pub id_span: Span,
    pub name: Option<String>,
    /// The quoted name with its quotes.
    pub name_span: Option<Span>,
    pub props: Vec<PropAst>,
    /// Byte offset where a new property can be appended on the node's line.
    pub insert_at: usize,
    pub children: Vec<Stmt>,
    /// The whole statement, from the shape keyword to the end of the line or the group's `}`.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyAst {
    pub time: f64,
    pub value: ValueAst,
    pub ease: Option<motif_core::Ease>,
    /// From the time to the end of the value or curve: the whole `0.6: 278 ease-out`.
    pub span: Span,
    pub time_span: Span,
    pub ease_span: Option<Span>,
}

/// `event step 0.1 0.3`: a named moment of an animation, at one or more times.
#[derive(Clone, Debug, PartialEq)]
pub struct EventAst {
    pub name: String,
    pub name_span: Span,
    /// Each time with the span of its number.
    pub times: Vec<(f64, Span)>,
    /// `id=…`: the hidden id of the event name.
    pub uid: Option<(String, Span)>,
    /// `key=value` pairs told to the game with the event, each with the span of its key.
    pub data: Vec<(String, motif_core::EventValue, Span)>,
    /// The source of the pairs, from the first key to the last value (an id among them too).
    pub data_span: Option<Span>,
    /// From `event` to the last word of the line.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackAst {
    pub node: String,
    pub prop: String,
    pub span: Span,
    pub keys: Vec<KeyAst>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CorrectiveKeyAst {
    pub x: f64,
    pub y: f64,
    pub value: ValueAst,
    pub span: Span,
}
#[derive(Clone, Debug, PartialEq)]
pub struct CorrectiveTrackAst {
    pub node: String,
    pub prop: String,
    pub span: Span,
    pub keys: Vec<CorrectiveKeyAst>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverrideAst {
    pub node: String,
    pub prop: String,
    pub span: Span,
    pub value: ValueAst,
}

/// `name=value` on a `symbol` or `use` line.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamAst {
    pub name: String,
    pub name_span: Span,
    pub value: ValueAst,
}

/// `use Coin coin1 "Монета" at 40 40 size=20`: one copy of a symbol. `node` is the group that
/// holds the copy (its id, name and own properties); its children come from the symbol.
#[derive(Clone, Debug, PartialEq)]
pub struct UseAst {
    pub symbol: String,
    pub symbol_span: Span,
    pub node: NodeAst,
    pub params: Vec<ParamAst>,
    /// `variant main` on the line: the variant of the symbol this copy is.
    pub variant: Option<VariantRef>,
}

/// `variant main` on a `use` line.
#[derive(Clone, Debug, PartialEq)]
pub struct VariantRef {
    pub name: String,
    pub name_span: Span,
    /// Both words.
    pub span: Span,
}

/// What a `use` line has and other object lines do not.
#[derive(Default)]
struct UseExtras {
    params: Vec<ParamAst>,
    variant: Option<VariantRef>,
}

/// `speed > 0.5`, `hover`, `not hover` in a transition.
#[derive(Clone, Debug, PartialEq)]
pub struct CondAst {
    pub input: String,
    pub span: Span,
    pub op: motif_core::CondOp,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MachineLine {
    /// `input speed 0`, `input hover false`, `input jump trigger`.
    Input { name: String, name_span: Span, kind: motif_core::InputKind, default: f64, uid: Option<(String, Span)> },
    /// `any at 40 12`: where the `any` box sits in the editor graph.
    AnyAt(f64, f64),
    /// `state Run anim Running at 220 40`.
    State { name: String, name_span: Span, anim: Option<(String, Span)>, at: Option<(f64, f64)>, uid: Option<(String, Span)> },
    /// `listen btn hover -> hover`: the pointer on an object drives an input.
    Listen { node: String, node_span: Span, event: motif_core::PointerEvent, input: String, input_span: Span },
    /// `Idle -> Run when speed > 0.5 at end blend 0.2s`; `from` is `None` for `any`.
    Transition { from: Option<String>, from_span: Span, to: String, to_span: Span, conds: Vec<CondAst>, at_end: bool, blend: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MachineLineAst {
    pub line: MachineLine,
    /// The whole line, without its line break.
    pub span: Span,
}

/// `upper 12 0.8 at 10 2 14 3`: one stroke of the weight brush — the bone, the brush radius,
/// the strength (negative erases) and the points it went through, in the shape's space.
#[derive(Clone, Debug, PartialEq)]
pub struct StrokeAst {
    pub bone: String,
    pub bone_span: Span,
    pub radius: f64,
    pub amount: f64,
    pub points: Vec<(f64, f64)>,
    /// The whole line, without its line break.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stmt {
    /// `motif 1`: the format version, first in the file.
    Format,
    Parameter {
        parameter: motif_core::PoseParameter,
        span: Span,
        value_span: Span,
        uid: Option<(String, Span)>,
    },
    Driver {
        parameter: String,
        tracks: Vec<TrackAst>,
        span: Span,
    },
    /// `physics sway from turn 1 body 0.5 spring 3 0.3 gain 1`.
    Physics {
        physics: motif_core::ParamPhysics,
        output_span: Span,
        input_spans: Vec<Span>,
        span: Span,
    },
    /// `joystick look "Взгляд" x turn y nod`.
    Joystick {
        joystick: motif_core::Joystick,
        x_span: Span,
        y_span: Span,
        span: Span,
    },
    Corrective {
        id: String,
        parameters: [String; 2],
        tracks: Vec<CorrectiveTrackAst>,
        span: Span,
        close: usize,
    },
    Artboard {
        name: Option<String>,
        width: f64,
        height: f64,
        props: Vec<PropAst>,
    },
    Let {
        name: String,
        name_span: Span,
        value: ValueAst,
    },
    /// `let sky = linear 90 #6fb8ff #ffffff`: a gradient of the palette. `values` are what a
    /// `gradient` property takes: the kind word, the angle of a linear one, the colors.
    LetGradient {
        name: String,
        name_span: Span,
        values: Vec<ValueAst>,
    },
    /// `backdrop "ref.png" at 0 0 scale 1 opacity 0.5 hidden`: a reference picture for the editor.
    Backdrop {
        file: String,
        props: Vec<PropAst>,
        span: Span,
    },
    /// `guide x 120 locked`: a guide line of the editor, vertical (`x`) or horizontal (`y`).
    Guide {
        vertical: bool,
        at: ValueAst,
        locked: bool,
        span: Span,
    },
    /// `world gravity 0 900 wind 200 0 gust 0.4`: the scene's gravity and wind.
    World {
        props: Vec<PropAst>,
        span: Span,
    },
    /// `directions 8 turn head body mirror`: the sides a character is shot from.
    Directions {
        count: ValueAst,
        /// The objects turned to face each side, with where each is written.
        turn: Vec<(String, Span)>,
        mirror: bool,
        span: Span,
    },
    Node(NodeAst),
    /// `style card fill #ffffff stroke ink 2 r 10`: a named look that objects take with
    /// `style card` on their line.
    Style {
        name: String,
        name_span: Span,
        props: Vec<PropAst>,
        /// Byte offset where a new property can be appended on the style's line.
        insert_at: usize,
        /// From `style` to the last value of the line.
        span: Span,
    },
    /// `theme dark { … }`: other values for names of the palette and for styles. The scene is
    /// read with one theme, or with none.
    Theme {
        name: String,
        name_span: Span,
        entries: Vec<ThemeEntryAst>,
        /// From `theme` to the closing brace.
        span: Span,
        /// Byte offset of the closing brace: a new entry is written before it.
        close: usize,
    },
    /// `symbol Coin size=16 color=#ffd23f { … }`: a reusable piece, drawn only through `use`.
    Symbol {
        name: String,
        name_span: Span,
        /// `clip`: the first object of every copy is a mask for the others.
        clip: bool,
        params: Vec<ParamAst>,
        body: Vec<Stmt>,
        /// From `symbol` to the closing brace.
        span: Span,
    },
    Use(UseAst),
    /// `include "kit.msc"`: the colors, gradients, styles, themes and symbols another file gives.
    /// `body` is those lines of the file, every one written where the `include` line is.
    Include {
        /// The file as it is written.
        path: String,
        path_span: Span,
        /// From `include` to the closing quote.
        span: Span,
        body: Vec<Stmt>,
    },
    /// `variant main face=#ff5a36 hide icon` inside a `symbol` block: a named set of parameter
    /// values and of objects that are not shown. A copy takes it with `variant main`.
    Variant {
        name: String,
        name_span: Span,
        values: Vec<ParamAst>,
        /// The objects it hides, by their ids inside the symbol.
        hide: Vec<(String, Span)>,
        /// The objects it shows though the symbol has them `hidden`.
        show: Vec<(String, Span)>,
        /// The whole line.
        span: Span,
    },
    /// `tags кнопка меню` inside a `symbol` block: the words the library finds the symbol by.
    Tags {
        tags: Vec<(String, Span)>,
        /// The whole line.
        span: Span,
    },
    For {
        var: String,
        from: ValueAst,
        to: ValueAst,
        body: Vec<Stmt>,
    },
    Anim {
        name: String,
        duration: f64,
        looping: bool,
        tracks: Vec<TrackAst>,
        events: Vec<EventAst>,
        span: Span,
        /// Offset of the block's closing brace (where new tracks are inserted).
        close: usize,
        duration_span: Span,
        /// The `loop` word, when present.
        loop_span: Option<Span>,
        uid: Option<(String, Span)>,
    },
    /// `machine Player { … }`: states, the transitions between them and the inputs they read.
    Machine {
        name: String,
        name_span: Span,
        lines: Vec<MachineLineAst>,
        span: Span,
        /// Offset of the block's closing brace.
        close: usize,
    },
    /// `weights arm { upper 12 0.8 at 10 2 14 3 }`: weight-brush strokes over a skinned shape.
    Weights {
        node: String,
        node_span: Span,
        strokes: Vec<StrokeAst>,
        span: Span,
        /// Offset of the block's closing brace.
        close: usize,
    },
    /// `close` is the offset of the block's closing brace (where new entries are inserted).
    Override {
        entries: Vec<OverrideAst>,
        close: usize,
        /// Offset of the `override` keyword.
        start: usize,
    },
}

/// The words of a repeat that follow its numbers: `repeat grid 4 2 step 40 30`. The ones that
/// start with `vary-` say how the repeats differ from the written one.
pub const REPEAT_WORDS: [&str; 10] = ["step", "arc", "offset", "upright", "mirror", "vary-at", "vary-rot", "vary-scale", "vary-fill", "vary-seed"];

/// The fewest and the most values a word of a repeat takes.
pub fn repeat_word_arity(word: &str) -> (usize, usize) {
    match word {
        "step" | "vary-at" => (1, 2),
        "upright" | "mirror" => (0, 0),
        "vary-fill" => (2, 2),
        _ => (1, 1),
    }
}

/// Properties a node line accepts, with their minimum and maximum number of values.
pub fn prop_arity(key: &str) -> Option<(usize, usize)> {
    Some(match key {
        "at" | "deform" => (2, 2),
        "forms" => (1, 256),
        "match" => (1, 64),
        "contour" | "visible" => (1, 1),
        k if matches!(motif_core::Prop::from_path_name(k), Some(motif_core::Prop::WarpX(_) | motif_core::Prop::WarpY(_))) => (1, 1),
        "size" | "scale" | "stroke" | "skew" => (1, 2),
        "rot" | "opacity" | "points" | "inner" | "fill" | "cap" | "join" | "blend" => (1, 1),
        "r" => (1, 4),
        "pivot" => (2, 2),
        "dash" => (1, 8),
        "shadow" | "inset" => (3, 4),
        "glow" => (2, 3),
        "noise" => (1, 2),
        // The variant of a symbol, on a `use` line only: read apart from the properties.
        "variant" => (1, 1),
        "hidden" | "clip" | "evenodd" => (0, 0),
        "d" | "content" => (1, 1),
        "font" | "font-size" | "letter-spacing" | "line-height" | "align" | "reveal" | "wave" | "phase" => (1, 1),
        "blur" | "elevation" => (1, 1),
        "outline" => (2, 8),
        // `gradient linear 90 #a #b`, or a gradient of the palette by its name: `gradient sky`.
        "gradient" | "stroke-gradient" => (1, 10),
        "len" | "chain" | "skin-sharp" | "ik" => (1, 1),
        "flip" | "solid" | "socket" | "area" => (0, 0),
        "soft" => (0, 1),
        "spring" | "jiggle" => (0, 2),
        "squash" => (0, 3),
        "on" | "lat" | "lon" | "alt" | "yaw" | "pitch" => (1, 1),
        "wrap" => (0, 0),
        "emit" => (0, 1),
        "burst" | "life" | "speed" | "angle" | "spread" | "drag" | "fade" | "grow" | "spin" => (1, 1),
        "pressure" | "friction" | "damp" | "gravity" | "drive" => (1, 1),
        "skin" => (1, 16),
        "rope" | "cloth" => (0, 2),
        "pin" => (1, 4),
        "wind" => (1, 1),
        "tie" | "hang" => (1, 2),
        "links" => (1, 1),
        "morph" => (1, 9),
        "extrude" => (1, 2),
        "locked" | "fit" => (0, 0),
        "ui" => (0, 1),
        "part" | "style" | "no" => (1, 1),
        "dial" => (0, 2),
        "value" => (1, 1),
        "radio" => (1, 1),
        "stack" | "anchor" => (1, 2),
        "combine" => (1, 1),
        "gap" | "pad" => (1, 1),
        "slice" => (1, 4),
        "rough" => (1, 2),
        "boil" | "bands" | "seed" => (1, 1),
        "hatch" => (2, 5),
        "grain" => (1, 3),
        "fluid" => (0, 1),
        "flow" => (1, 1),
        "roll" => (0, 2),
        "weight" | "sail" => (1, 1),
        "pull" | "fan" | "range" | "cone" => (1, 1),
        // `repeat grid 4 2 step 40 30`, `repeat circle 8 arc 90 upright`, `repeat along frame 12
        // offset 8`: the kind word, the id of the outline for `along`, how many, then the words
        // of the repeat with their numbers. All of it is one property.
        "repeat" => (2, 12),
        _ => return None,
    })
}

/// What a `style` line may hold: how an object looks. Where it is, how big it is, what it is
/// made of and how it behaves stay on the object's own line.
pub const STYLE_KEYS: [&str; 28] = [
    "fill",
    "gradient",
    "stroke",
    "stroke-gradient",
    "dash",
    "cap",
    "join",
    "outline",
    "opacity",
    "blend",
    "r",
    "shadow",
    "inset",
    "glow",
    "blur",
    "noise",
    "elevation",
    "rough",
    "boil",
    "bands",
    "hatch",
    "grain",
    "seed",
    "font",
    "font-size",
    "letter-spacing",
    "line-height",
    "align",
];

pub struct Parser<'a> {
    src: &'a str,
    toks: Vec<Token>,
    pos: usize,
    pub errors: Vec<ScriptError>,
    /// Names from `let` and `for`: such a name is a value even where it is also a property
    /// (`let skin = #5ee0a0` then `fill skin`).
    vars: std::collections::HashSet<String>,
    /// Whether a statement was read: the format version can only come before any.
    started: bool,
    /// The folder of the file being read: the file of an `include` is found from it.
    base: Option<std::path::PathBuf>,
    /// How many blocks are open around the statement being read.
    nesting: usize,
    /// Where each statement of the file itself is among the tokens, in the order of
    /// [`Parser::block`]'s answer for the whole file.
    pub top: Vec<std::ops::Range<usize>>,
    /// What each `include` of the file read, in the order written.
    pub included: Vec<std::sync::Arc<crate::include::Loaded>>,
    /// An `include` named a file that could not be read at all.
    pub missing: bool,
    /// The files whose lines are read already: a file included twice gives its lines once.
    given: Vec<std::path::PathBuf>,
}

impl<'a> Parser<'a> {
    pub fn new(src: &'a str, toks: Vec<Token>) -> Self {
        Parser {
            src,
            toks,
            pos: 0,
            errors: Vec::new(),
            vars: Default::default(),
            started: false,
            base: None,
            nesting: 0,
            top: Vec::new(),
            included: Vec::new(),
            missing: false,
            given: Vec::new(),
        }
    }

    /// The parser of a script saved in `base`: the files it includes are found from there.
    pub fn in_folder(mut self, base: Option<&std::path::Path>) -> Self {
        self.base = base.map(std::path::Path::to_path_buf);
        self
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|t| &t.tok)
    }

    fn peek_span(&self) -> Span {
        self.toks.get(self.pos).map_or(Span::new(self.src.len(), self.src.len()), |t| t.span)
    }

    fn next(&mut self) -> Option<Token> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    fn err(&self, span: Span, msg: impl Into<String>) -> ScriptError {
        ScriptError::at(self.src, span.start, msg)
    }

    fn at_line_end(&self) -> bool {
        matches!(self.peek(), None | Some(Tok::Newline))
    }

    /// Skips the rest of the current line (used to recover after an error).
    fn skip_line(&mut self) {
        let mut depth = 0i32;
        while let Some(t) = self.peek() {
            match t {
                Tok::BlockOpen => depth += 1,
                Tok::BlockClose if depth > 0 => depth -= 1,
                Tok::Newline if depth == 0 => break,
                _ => {}
            }
            self.pos += 1;
        }
    }

    fn ident(&mut self, what: &str) -> Result<(String, Span), ScriptError> {
        match self.next() {
            Some(Token { tok: Tok::Ident(s), span }) => Ok((s, span)),
            Some(t) => Err(self.err(t.span, format!("ожидалось {what}"))),
            None => Err(self.err(self.peek_span(), format!("ожидалось {what}"))),
        }
    }

    /// `id=k7f2` before the end of a line: the hidden id a game binds to, kept when the thing
    /// is renamed. `None` when the line has none.
    fn uid(&mut self) -> Result<Option<(String, Span)>, ScriptError> {
        if !(self.word_is("id") && matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Eq))) {
            return Ok(None);
        }
        self.pos += 2;
        let (id, span) = self.ident("id из букв и цифр, например id=k7f2")?;
        if id.contains('{') {
            return Err(self.err(span, "id пишется буквами и цифрами, без выражений"));
        }
        Ok(Some((id, span)))
    }

    fn expect(&mut self, tok: Tok, what: &str) -> Result<Span, ScriptError> {
        match self.next() {
            Some(t) if t.tok == tok => Ok(t.span),
            Some(t) => Err(self.err(t.span, format!("ожидалось {what}"))),
            None => Err(self.err(self.peek_span(), format!("ожидалось {what}"))),
        }
    }

    fn is_value_start(&self) -> bool {
        match self.peek() {
            Some(Tok::Num(_) | Tok::Color(_) | Tok::Expr(_) | Tok::Seconds(_)) => true,
            Some(Tok::Ident(s)) => prop_arity(s).is_none() || self.vars.contains(s),
            _ => false,
        }
    }

    fn value(&mut self) -> Result<ValueAst, ScriptError> {
        let t = self.next().ok_or_else(|| self.err(self.peek_span(), "ожидалось значение"))?;
        let kind = match t.tok {
            Tok::Num(v) | Tok::Seconds(v) => ValueKind::Num(v),
            Tok::Color(c) => ValueKind::Color(c),
            Tok::Expr(e) => ValueKind::Expr(e),
            Tok::Ident(s) if s == "none" => ValueKind::None,
            Tok::Ident(s) => ValueKind::Ref(s),
            _ => return Err(self.err(t.span, "ожидалось значение: число, цвет, имя или {выражение}")),
        };
        Ok(ValueAst { kind, span: t.span })
    }

    /// Parses statements until the end of input or a closing brace (for blocks).
    pub fn block(&mut self, nested: bool) -> Vec<Stmt> {
        self.nesting += usize::from(nested);
        let out = self.lines(nested);
        self.nesting -= usize::from(nested);
        out
    }

    fn lines(&mut self, nested: bool) -> Vec<Stmt> {
        let mut out = Vec::new();
        loop {
            match self.peek() {
                None => {
                    if nested {
                        self.errors.push(self.err(self.peek_span(), "не хватает закрывающей «}»"));
                    }
                    return out;
                }
                Some(Tok::Newline) => {
                    self.pos += 1;
                }
                Some(Tok::BlockClose) => {
                    if nested {
                        return out;
                    }
                    let span = self.peek_span();
                    self.errors.push(self.err(span, "лишняя «}»"));
                    self.pos += 1;
                }
                Some(_) => {
                    let start = self.pos;
                    match self.statement() {
                        Ok(s) => {
                            if !nested {
                                self.top.push(start..self.pos);
                            }
                            out.push(s);
                        }
                        Err(e) => {
                            self.errors.push(e);
                            self.skip_line();
                        }
                    }
                }
            }
        }
    }

    /// `include "kit.msc"`: reads the file and the lines it gives. They are read with the names
    /// of that file only, as the file reads them itself, and every place in them is the place
    /// of the `include` line: the scene has nowhere else to show.
    fn include(&mut self, start: usize) -> Result<Stmt, ScriptError> {
        let (path, path_span) = match self.next() {
            Some(Token { tok: Tok::Str(s), span }) => (s, span),
            Some(t) => return Err(self.err(t.span, "после include — имя файла в кавычках: include \"kit.msc\"")),
            None => return Err(self.err(self.peek_span(), "после include — имя файла в кавычках: include \"kit.msc\"")),
        };
        if !self.at_line_end() {
            return Err(self.err(self.peek_span(), "в строке include пишется только имя файла: include \"kit.msc\""));
        }
        if self.nesting > 0 {
            return Err(self.err(Span::new(start, start), "include пишется на верхнем уровне файла, не внутри группы, цикла или символа"));
        }
        let span = Span::new(start, path_span.end);
        let file = match &self.base {
            Some(base) => crate::include::resolve(base, &path).map_err(|m| self.err(path_span, m))?,
            None => {
                return Err(self
                    .err(path_span, format!("include \"{path}\": у сцены нет папки, от которой искать файл. Сохраните сцену в файл или читайте её из файла")));
            }
        };
        let lib = match crate::include::load(&file) {
            Ok(lib) => lib,
            Err(m) => {
                self.missing = true;
                return Err(self.err(path_span, m));
            }
        };
        if let Some(e) = &lib.error {
            self.errors.push(self.err(path_span, format!("в подключённом файле «{path}» ошибка, {e}")));
        }
        let mut toks = Vec::new();
        lib.toks(&mut self.given, &mut toks);
        for t in &mut toks {
            t.span = span;
        }
        let mut inner = Parser::new(self.src, toks);
        inner.started = true;
        let body = inner.block(false);
        // A file with no errors of its own reads here as it reads there.
        if lib.error.is_none() {
            self.errors.append(&mut inner.errors);
        }
        self.vars.extend(inner.vars);
        self.included.push(lib);
        Ok(Stmt::Include { path, path_span, span, body })
    }

    fn close_block(&mut self) -> Result<usize, ScriptError> {
        let span = self.peek_span();
        self.expect(Tok::BlockClose, "«}»")?;
        Ok(span.start)
    }

    fn statement(&mut self) -> Result<Stmt, ScriptError> {
        let first = !std::mem::replace(&mut self.started, true);
        let (word, span) = self.ident(
            "команда: artboard, include, world, directions, backdrop, let, style, theme, rect, ellipse, star, polygon, path, group, symbol, use, for, anim, machine, weights или override",
        )?;
        match word.as_str() {
            "motif" => {
                let (v, v_span) = self.num("номер версии формата")?;
                if !first {
                    return Err(self.err(span, "«motif N» — версия формата, она пишется только первой строкой файла"));
                }
                if v.fract() != 0.0 || v < 1.0 {
                    return Err(self.err(v_span, "версия формата — целое число от 1"));
                }
                if v > crate::format::VERSION as f64 {
                    return Err(self.err(
                        v_span,
                        format!(
                            "файл сохранён более новой версией Motif (формат {v}), эта читает формат до {}. Обновите Motif (update.bat)",
                            crate::format::VERSION
                        ),
                    ));
                }
                Ok(Stmt::Format)
            }
            "artboard" => self.artboard(),
            "backdrop" => self.backdrop(span.start),
            "guide" => self.guide(span.start),
            "world" => self.world(span.start),
            "directions" => self.directions(span.start),
            "let" => {
                let (name, name_span) = self.ident("имя переменной")?;
                self.vars.insert(name.clone());
                self.expect(Tok::Eq, "«=»")?;
                if let Some(values) = self.palette_gradient()? {
                    return Ok(Stmt::LetGradient { name, name_span, values });
                }
                let value = self.value()?;
                Ok(Stmt::Let { name, name_span, value })
            }
            "style" => self.style(span.start),
            "theme" => self.theme(span),
            "include" => self.include(span.start),
            "for" => {
                let (var, _) = self.ident("имя переменной цикла")?;
                self.vars.insert(var.clone());
                let (kw, kw_span) = self.ident("«in»")?;
                if kw != "in" {
                    return Err(self.err(kw_span, "ожидалось «in»"));
                }
                let from = self.value()?;
                self.expect(Tok::DotDot, "«..»")?;
                let to = self.value()?;
                self.expect(Tok::BlockOpen, "«{» в конце строки")?;
                let body = self.block(true);
                self.close_block()?;
                Ok(Stmt::For { var, from, to, body })
            }
            "anim" => self.anim(span),
            "parameter" => self.pose_parameter(span),
            "joystick" => self.joystick(span),
            "physics" => self.param_physics(span),
            "driver" => self.pose_driver(span),
            "corrective" => self.pose_corrective(span),
            "machine" => self.machine(span),
            "weights" => self.weights(span),
            "symbol" => {
                let (name, name_span) = self.ident("имя символа")?;
                let mut params = Vec::new();
                let mut clip = false;
                while !self.at_line_end() && self.peek() != Some(&Tok::BlockOpen) {
                    if matches!(self.peek(), Some(Tok::Ident(w)) if w == "clip") && !matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Eq)) {
                        self.pos += 1;
                        clip = true;
                        continue;
                    }
                    params.push(self.param()?);
                }
                self.expect(Tok::BlockOpen, "«{» в конце строки")?;
                let body = self.block(true);
                let close = self.close_block()?;
                Ok(Stmt::Symbol { name, name_span, clip, params, body, span: Span::new(span.start, close + 1) })
            }
            "use" => {
                let (symbol, symbol_span) = self.ident("имя символа после use")?;
                let mut extras = UseExtras::default();
                let node = self.node_line(ShapeKind::Group, span.start, Some(&mut extras))?;
                Ok(Stmt::Use(UseAst { symbol, symbol_span, node, params: extras.params, variant: extras.variant }))
            }
            "variant" => {
                let (name, name_span) = self.ident("имя варианта: variant main face=#ff5a36 hide icon")?;
                let mut values = Vec::new();
                let mut hide = Vec::new();
                let mut show = Vec::new();
                let mut end = name_span.end;
                while !self.at_line_end() {
                    if matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Eq)) {
                        let p = self.param()?;
                        end = p.value.span.end;
                        values.push(p);
                        continue;
                    }
                    let (word, word_span) = self.ident("значение параметра (имя=значение), hide или show и id объектов")?;
                    let list = match word.as_str() {
                        "hide" => &mut hide,
                        "show" => &mut show,
                        _ => {
                            return Err(self.err(
                                word_span,
                                format!(
                                    "в варианте пишутся значения параметров (имя=значение), hide с id скрытых объектов и show с id показанных, а не «{word}»"
                                ),
                            ));
                        }
                    };
                    let before = list.len();
                    // The ids run to the next value, to the other list or to the end of the line.
                    while matches!(self.peek(), Some(Tok::Ident(w)) if w != "hide" && w != "show")
                        && !matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Eq))
                    {
                        let (id, id_span) = self.ident("id объекта")?;
                        end = id_span.end;
                        list.push((id, id_span));
                    }
                    if list.len() == before {
                        let what = if word == "hide" { "скрывает: hide icon" } else { "показывает: show badge" };
                        return Err(self.err(word_span, format!("после {word} нужны id объектов символа, которые вариант {what}")));
                    }
                }
                Ok(Stmt::Variant { name, name_span, values, hide, show, span: Span::new(span.start, end) })
            }
            "tags" => {
                let mut tags = Vec::new();
                let mut end = span.end;
                while !self.at_line_end() {
                    let hint = "после tags — слова, по которым символ ищут в библиотеке: tags кнопка меню (слово с пробелом пишется в кавычках)";
                    match self.next() {
                        Some(Token { tok: Tok::Ident(w) | Tok::Str(w), span: at }) if !w.trim().is_empty() => {
                            end = at.end;
                            tags.push((w.trim().to_string(), at));
                        }
                        Some(t) => return Err(self.err(t.span, hint)),
                        None => break,
                    }
                }
                if tags.is_empty() {
                    return Err(self.err(span, "после tags — слова, по которым символ ищут в библиотеке: tags кнопка меню"));
                }
                Ok(Stmt::Tags { tags, span: Span::new(span.start, end) })
            }
            "override" => {
                self.expect(Tok::BlockOpen, "«{» в конце строки")?;
                let mut entries = Vec::new();
                loop {
                    match self.peek() {
                        Some(Tok::Newline) => self.pos += 1,
                        Some(Tok::BlockClose) | None => break,
                        Some(_) => match self.override_entry() {
                            Ok(e) => entries.push(e),
                            Err(e) => {
                                self.errors.push(e);
                                self.skip_line();
                            }
                        },
                    }
                }
                let close = self.close_block()?;
                Ok(Stmt::Override { entries, close, start: span.start })
            }
            kw => match ShapeKind::from_keyword(kw) {
                Some(kind) => self.node(kind, span.start),
                None => Err(self.err(span, format!("неизвестная команда «{kw}»"))),
            },
        }
    }

    fn artboard(&mut self) -> Result<Stmt, ScriptError> {
        let name = match self.peek() {
            Some(Tok::Str(_)) => match self.next().map(|t| t.tok) {
                Some(Tok::Str(s)) => Some(s),
                _ => None,
            },
            _ => None,
        };
        let (width, height) = match self.next() {
            Some(Token { tok: Tok::Size(w, h), .. }) => (w, h),
            Some(t) => return Err(self.err(t.span, "ожидался размер артборда, например 480x360")),
            None => return Err(self.err(self.peek_span(), "ожидался размер артборда, например 480x360")),
        };
        let mut props = Vec::new();
        while !self.at_line_end() {
            let (key, key_span) = self.ident("свойство артборда: bg, light, ui, game, cell или tile")?;
            let values = match key.as_str() {
                "bg" | "light" => vec![self.value()?],
                "ui" | "game" | "tile" | "tile-x" | "tile-y" => Vec::new(),
                "cell" => vec![self.value()?, self.value()?],
                _ => return Err(self.err(key_span, format!("у артборда нет свойства «{key}»: bg, light, ui, game, cell, tile, tile-x, tile-y"))),
            };
            props.push(PropAst { key, key_span, values });
        }
        Ok(Stmt::Artboard { name, width, height, props })
    }

    fn backdrop(&mut self, start: usize) -> Result<Stmt, ScriptError> {
        let file = match self.next() {
            Some(Token { tok: Tok::Str(s), .. }) => s,
            Some(t) => return Err(self.err(t.span, "после backdrop нужен файл в кавычках, например backdrop \"эскиз.png\"")),
            None => return Err(self.err(self.peek_span(), "после backdrop нужен файл в кавычках")),
        };
        let mut end = self.toks[self.pos - 1].span.end;
        let mut props = Vec::new();
        while !self.at_line_end() {
            let (key, key_span) = self.ident("свойство подложки: at, scale, opacity, hidden, sheet, hide или show")?;
            // Names of layers in quotes, one or more.
            if key == "hide" || key == "show" {
                let mut values = Vec::new();
                while let Some(Tok::Str(_)) = self.peek() {
                    if let Some(Token { tok: Tok::Str(s), span }) = self.next() {
                        values.push(ValueAst { kind: ValueKind::Path(s), span });
                    }
                }
                let Some(last) = values.last() else {
                    return Err(self.err(key_span, format!("после {key} нужны имена слоёв в кавычках, например {key} \"Фон\"")));
                };
                end = last.span.end;
                props.push(PropAst { key, key_span, values });
                continue;
            }
            let n = match key.as_str() {
                "at" | "sheet" => 2,
                "scale" | "opacity" | "frames" | "fps" | "frame" => 1,
                "hidden" => 0,
                _ => {
                    return Err(
                        self.err(key_span, format!("у подложки нет свойства «{key}»: at, scale, opacity, hidden, sheet, frames, fps, frame, hide, show"))
                    );
                }
            };
            let mut values = Vec::new();
            for _ in 0..n {
                values.push(self.value()?);
            }
            end = values.last().map_or(key_span.end, |v| v.span.end);
            props.push(PropAst { key, key_span, values });
        }
        Ok(Stmt::Backdrop { file, props, span: Span::new(start, end) })
    }

    fn guide(&mut self, start: usize) -> Result<Stmt, ScriptError> {
        let hint = "после guide нужна ось и место: guide x 120 — вертикальная линия, guide y 80 — горизонтальная";
        let (axis, axis_span) = self.ident(hint)?;
        let vertical = match axis.as_str() {
            "x" => true,
            "y" => false,
            _ => return Err(self.err(axis_span, hint)),
        };
        let at = self.value()?;
        let mut end = at.span.end;
        let mut locked = false;
        while !self.at_line_end() {
            let (key, key_span) = self.ident("locked")?;
            if key != "locked" {
                return Err(self.err(key_span, format!("у направляющей нет свойства «{key}»: только locked")));
            }
            (locked, end) = (true, key_span.end);
        }
        Ok(Stmt::Guide { vertical, at, locked, span: Span::new(start, end) })
    }

    fn world(&mut self, start: usize) -> Result<Stmt, ScriptError> {
        let mut end = self.toks[self.pos - 1].span.end;
        let mut props = Vec::new();
        while !self.at_line_end() {
            let (key, key_span) = self.ident("свойство мира: gravity, wind или gust")?;
            let n = match key.as_str() {
                "gravity" | "wind" => 2,
                "gust" => 1,
                _ => return Err(self.err(key_span, format!("у мира нет свойства «{key}»: gravity X Y, wind X Y, gust 0–1"))),
            };
            let mut values = Vec::new();
            for _ in 0..n {
                values.push(self.value()?);
            }
            end = values.last().map_or(key_span.end, |v| v.span.end);
            props.push(PropAst { key, key_span, values });
        }
        Ok(Stmt::World { props, span: Span::new(start, end) })
    }

    fn directions(&mut self, start: usize) -> Result<Stmt, ScriptError> {
        let count = self.value()?;
        let mut end = count.span.end;
        let mut turn = Vec::new();
        let mut mirror = false;
        while !self.at_line_end() {
            let (key, key_span) = self.ident("turn ID… или mirror")?;
            end = key_span.end;
            match key.as_str() {
                "turn" => {
                    while matches!(self.peek(), Some(Tok::Ident(w)) if w != "mirror") {
                        let (id, id_span) = self.ident("id объекта")?;
                        end = id_span.end;
                        turn.push((id, id_span));
                    }
                    if turn.is_empty() {
                        return Err(self.err(key_span, "после turn — id объектов, которые поворачиваются: turn head body"));
                    }
                }
                "mirror" => mirror = true,
                _ => return Err(self.err(key_span, format!("у directions нет «{key}»: directions 8 turn head mirror"))),
            }
        }
        Ok(Stmt::Directions { count, turn, mirror, span: Span::new(start, end) })
    }

    /// `name=value`, with a value of its own: number, colour, name or `{expression}`.
    fn param(&mut self) -> Result<ParamAst, ScriptError> {
        let (name, name_span) = self.ident("параметр вида имя=значение")?;
        self.expect(Tok::Eq, &format!("«=» после «{name}»: параметр пишется как {name}=значение"))?;
        Ok(ParamAst { name, name_span, value: self.value()? })
    }

    fn node(&mut self, kind: ShapeKind, start: usize) -> Result<Stmt, ScriptError> {
        Ok(Stmt::Node(self.node_line(kind, start, None)?))
    }

    /// A node line and, for a group, its block. A `use` line passes `params` and may have
    /// `name=value` parameters among its properties, but no block.
    fn node_line(&mut self, kind: ShapeKind, start: usize, mut params: Option<&mut UseExtras>) -> Result<NodeAst, ScriptError> {
        let (id, id_span) = self.ident("id объекта")?;
        // A property name is fine as an id (`ellipse shadow "Тень"`) unless values follow it,
        // which means the id was left out (`rect at 10 20`).
        if prop_arity(&id).is_some() && (self.is_value_start() || prop_arity(&id) == Some((0, 0))) {
            return Err(self.err(id_span, format!("«{id}» — это свойство; сначала укажите id объекта")));
        }
        let mut name = None;
        let mut name_span = None;
        let mut insert_at = id_span.end;
        if let Some(Tok::Str(_)) = self.peek() {
            let t = self.next().unwrap();
            if let Tok::Str(s) = t.tok {
                name = Some(s);
            }
            name_span = Some(t.span);
            insert_at = t.span.end;
        }
        let mut props = Vec::new();
        while !self.at_line_end() && self.peek() != Some(&Tok::BlockOpen) {
            if let Some(extras) = params.as_deref_mut()
                && matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Eq))
            {
                let p = self.param()?;
                insert_at = p.value.span.end;
                extras.params.push(p);
                continue;
            }
            let (key, key_span) = self.ident("свойство")?;
            if key == "variant" {
                let Some(extras) = params.as_deref_mut() else {
                    return Err(self.err(key_span, "variant пишется в строке use (какой вариант символа у копии) или строкой внутри symbol"));
                };
                let (name, name_span) = self.ident("имя варианта после variant")?;
                if extras.variant.is_some() {
                    return Err(self.err(key_span, "вариант у копии один"));
                }
                insert_at = name_span.end;
                extras.variant = Some(VariantRef { name, name_span, span: Span::new(key_span.start, name_span.end) });
                continue;
            }
            let Some((min, max)) = prop_arity(&key) else {
                return Err(self.err(key_span, format!("неизвестное свойство «{key}»")));
            };
            let mut values = Vec::new();
            if key == "forms" || key == "match" {
                while values.len() < max && matches!(self.peek(), Some(Tok::Str(_))) {
                    if let Some(Token { tok: Tok::Str(s), span }) = self.next() {
                        values.push(ValueAst { kind: ValueKind::Path(s), span });
                    }
                }
            }
            if key == "d" || key == "content" {
                match self.next() {
                    Some(Token { tok: Tok::Str(s), span }) => values.push(ValueAst { kind: ValueKind::Path(s), span }),
                    _ if key == "content" => return Err(self.err(key_span, "после content нужен текст в кавычках, например content \"Привет\"")),
                    _ => return Err(self.err(key_span, "после d нужен контур в кавычках, например d \"M 0 0 L 40 0 L 20 30 Z\"")),
                }
            }
            // Ids of objects: the IK target, the bones of a skin, the ball something sits on.
            if matches!(key.as_str(), "ik" | "skin" | "on" | "tie" | "hang" | "links" | "morph") {
                // `hang` takes one id, then where along the rope; `morph` up to eight, then how far.
                let ids = match key.as_str() {
                    "hang" => 1,
                    "morph" => 8,
                    _ => max,
                };
                while values.len() < ids
                    && let Some(Tok::Ident(s)) = self.peek()
                    && (values.is_empty() || prop_arity(s).is_none())
                {
                    let t = self.next().unwrap();
                    if let Tok::Ident(s) = t.tok {
                        values.push(ValueAst { kind: ValueKind::Path(s), span: t.span });
                    }
                }
                if values.is_empty() {
                    let hint = if key == "ik" {
                        "после ik нужен id цели, например ik hand_target"
                    } else if key == "on" {
                        "после on нужен id шара, например on planet"
                    } else if key == "tie" {
                        "после tie нужен id объекта, который держит конец верёвки, например tie hand"
                    } else if key == "morph" {
                        "после morph нужны id фигур, в которые перетекает эта, например morph star heart"
                    } else if key == "hang" || key == "links" {
                        "нужен id верёвки, например hang rope или links rope"
                    } else {
                        "после skin нужны id костей, например skin arm forearm"
                    };
                    return Err(self.err(key_span, hint));
                }
            }
            // A repeat is read whole: its kind, the id of the outline for `along`, how many, then
            // its own words (`step`, `arc`, `offset`, `upright`, `vary-rot`…) with their numbers. These words
            // mean something only here, so an object may still be called `arc` or `step`.
            if key == "repeat" {
                if params.is_some() {
                    return Err(
                        self.err(key_span, "копия символа сама не повторяется: положите её в группу с повтором — group row repeat grid 4 1 step 40 0 { … }")
                    );
                }
                const HINT: &str = "после repeat нужен вид повтора: grid (сетка), circle (по кругу), along (вдоль контура) или mirror (зеркало) — repeat grid 4 2 step 40 30, repeat circle 8, repeat along frame 12, repeat mirror x";
                let kind = match self.next() {
                    Some(Token { tok: Tok::Ident(s), span }) if matches!(s.as_str(), "grid" | "circle" | "along" | "mirror") => {
                        values.push(ValueAst { kind: ValueKind::Ref(s.clone()), span });
                        s
                    }
                    _ => return Err(self.err(key_span, HINT)),
                };
                if kind == "along" {
                    match self.next() {
                        Some(Token { tok: Tok::Ident(s), span }) => values.push(ValueAst { kind: ValueKind::Path(s), span }),
                        _ => {
                            return Err(
                                self.err(key_span, "после repeat along нужен id контура, вдоль которого идут повторы, и их число: repeat along frame 12")
                            );
                        }
                    }
                }
                // A mirror has no number: the lines it reflects in, `x`, `y` or both.
                while kind == "mirror" && matches!(self.peek(), Some(Tok::Ident(s)) if s == "x" || s == "y") {
                    let t = self.next().unwrap();
                    let Tok::Ident(axis) = t.tok else { unreachable!() };
                    values.push(ValueAst { kind: ValueKind::Ref(axis), span: t.span });
                }
                if kind == "mirror" && matches!(self.peek(), Some(Tok::Num(_) | Tok::Expr(_))) {
                    return Err(self.err(
                        key_span,
                        "у зеркала нет числа: repeat mirror x отражает слева направо, repeat mirror y сверху вниз, repeat mirror x y — во все четыре стороны. Несколько секторов — repeat circle 6 mirror",
                    ));
                }
                let counts = match kind.as_str() {
                    "grid" => 2,
                    "mirror" => 0,
                    _ => 1,
                };
                for _ in 0..counts {
                    if !self.is_value_start() {
                        let hint = match kind.as_str() {
                            "grid" => "сетке нужны число столбцов и число строк: repeat grid 4 2 step 40 30",
                            "circle" => "после repeat circle нужно число повторов: repeat circle 8",
                            _ => "после id контура нужно число повторов: repeat along frame 12",
                        };
                        return Err(self.err(key_span, hint));
                    }
                    values.push(self.value()?);
                }
                let word = |tok: Option<&Tok>| matches!(tok, Some(Tok::Ident(s)) if REPEAT_WORDS.contains(&s.as_str()));
                while word(self.peek()) {
                    let t = self.next().unwrap();
                    let Tok::Ident(name) = t.tok else { unreachable!() };
                    let (least, most) = repeat_word_arity(&name);
                    values.push(ValueAst { kind: ValueKind::Ref(name.clone()), span: t.span });
                    for k in 0..most {
                        // The number a word cannot do without is read whatever it is; the second
                        // number of `step` only when the next thing is not a word of the repeat.
                        if k >= least && (!self.is_value_start() || word(self.peek())) {
                            break;
                        }
                        if !self.is_value_start() {
                            let hint = match name.as_str() {
                                "step" => "после step нужен шаг сетки: step 40 30 (вправо и вниз) или step 40",
                                "arc" => "после arc нужна часть круга в градусах: arc 90",
                                "vary-at" => {
                                    "после vary-at нужно, на сколько самое большее сдвигать повторы: vary-at 3 2 (вправо-влево и вверх-вниз) или vary-at 3"
                                }
                                "vary-rot" => "после vary-rot нужно, на сколько градусов самое большее поворачивать повторы: vary-rot 15",
                                "vary-scale" => {
                                    "после vary-scale нужна доля, на которую повторы бывают больше и меньше: vary-scale 0.2 — от 0.8 до 1.2 размера"
                                }
                                "vary-fill" => "после vary-fill нужны цвет и доля от 0 до 1, сколько его самое большее подмешать: vary-fill #c0392b 0.4",
                                "vary-seed" => "после vary-seed нужно целое число, от которого считается разброс: vary-seed 7",
                                _ => "после offset нужно, на сколько отступить от контура внутрь: offset 8",
                            };
                            return Err(self.err(t.span, hint));
                        }
                        values.push(self.value()?);
                    }
                }
                insert_at = values.last().map_or(key_span.end, |v| v.span.end);
                props.push(PropAst { key, key_span, values });
                continue;
            }
            // The part a piece plays in its control: a plain word, even one that is also a property (`part fill`).
            if key == "part" {
                match self.next() {
                    Some(Token { tok: Tok::Ident(s), span }) => values.push(ValueAst { kind: ValueKind::Ref(s), span }),
                    _ => return Err(self.err(key_span, "после part нужна роль детали, например part fill или part text")),
                }
            }
            // The name of a style: a plain word, even one that is also a property (`style shadow`).
            if key == "style" {
                match self.next() {
                    Some(Token { tok: Tok::Ident(s), span }) => values.push(ValueAst { kind: ValueKind::Ref(s), span }),
                    _ => return Err(self.err(key_span, "после style нужно имя стиля, например style card")),
                }
            }
            // What the object does not take from its style: `no shadow`.
            if key == "no" {
                match self.next() {
                    Some(Token { tok: Tok::Ident(s), span }) if STYLE_KEYS.contains(&s.as_str()) => values.push(ValueAst { kind: ValueKind::Ref(s), span }),
                    _ => return Err(self.err(key_span, "после no — свойство, которое объект не берёт из стиля, например no shadow или no gradient")),
                }
            }
            // A font file in quotes, or `font bold`.
            if key == "font"
                && let Some(Tok::Str(_)) = self.peek()
                && let Some(Token { tok: Tok::Str(s), span }) = self.next()
            {
                values.push(ValueAst { kind: ValueKind::Path(s), span });
            }
            // `scale 1.2 color=#fff`: a name before `=` is a parameter of the copy, not a value.
            while values.len() < max && self.is_value_start() && !(params.is_some() && matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Eq))) {
                values.push(self.value()?);
            }
            if values.len() < min {
                return Err(self.err(key_span, format!("свойству «{key}» нужно значений: {min}")));
            }
            insert_at = values.last().map_or(key_span.end, |v| v.span.end);
            props.push(PropAst { key, key_span, values });
        }
        let mut children = Vec::new();
        let mut end = insert_at;
        if self.peek() == Some(&Tok::BlockOpen) {
            if params.is_some() {
                return Err(self.err(self.peek_span(), "у use нет своего блока: содержимое берётся из символа"));
            }
            if !kind.is_container() {
                return Err(self.err(self.peek_span(), "вложенные объекты бывают только у group и bone"));
            }
            self.pos += 1;
            children = self.block(true);
            end = self.close_block()? + 1;
        }
        Ok(NodeAst { kind, id, id_span, name, name_span, props, insert_at, children, span: Span::new(start, end) })
    }

    /// `style card fill #ffffff stroke ink 2`: the name, then properties written as on an object's
    /// line. Only the ones that say how an object looks.
    fn style(&mut self, start: usize) -> Result<Stmt, ScriptError> {
        const HINT: &str = "после style нужно имя стиля и его свойства, например style card fill #ffffff stroke #1b1d24 2";
        if !matches!(self.peek(), Some(Tok::Ident(_))) {
            return Err(self.err(self.peek_span(), HINT));
        }
        // The line is read like an object's, so its errors speak of an id and of nested objects.
        let line = self.node_line(ShapeKind::Text, start, None).map_err(|e| {
            let message = if e.message.contains("id объекта") {
                HINT.to_string()
            } else if e.message.contains("вложенные объекты") {
                "стиль пишется одной строкой, без блока".to_string()
            } else {
                return e;
            };
            ScriptError { message, ..e }
        })?;
        if let Some(span) = line.name_span {
            return Err(self.err(span, "у стиля одно имя, без кавычек: style card fill #ffffff"));
        }
        if let Some(p) = line.props.iter().find(|p| !STYLE_KEYS.contains(&p.key.as_str())) {
            let why = if p.key == "style" {
                "стиль не берёт другой стиль".to_string()
            } else if p.key == "no" {
                "no пишется на строке объекта: так объект отказывается от свойства своего стиля".to_string()
            } else {
                format!("«{}» остаётся на строке объекта: стиль хранит только вид (заливка, обводка, скругление, тени, кисти, шрифт)", p.key)
            };
            return Err(self.err(p.key_span, why));
        }
        if line.props.is_empty() {
            return Err(self.err(line.id_span, HINT));
        }
        Ok(Stmt::Style { name: line.id, name_span: line.id_span, props: line.props, insert_at: line.insert_at, span: line.span })
    }

    fn path(&mut self) -> Result<(String, String, Span), ScriptError> {
        let (node, a) = self.ident("путь вида объект.свойство")?;
        self.expect(Tok::Dot, "«.» между объектом и свойством")?;
        let (prop, b) = self.ident("свойство")?;
        Ok((node, prop, Span::new(a.start, b.end)))
    }

    /// The values of a gradient of the palette after `=`, if one is written there: it starts
    /// with its kind, like the property does.
    fn palette_gradient(&mut self) -> Result<Option<Vec<ValueAst>>, ScriptError> {
        if !matches!(self.peek(), Some(Tok::Ident(k)) if (k == "linear" || k == "radial") && !self.vars.contains(k)) {
            return Ok(None);
        }
        let mut values = vec![self.value()?];
        while values.len() < 10 && self.is_value_start() {
            values.push(self.value()?);
        }
        Ok(Some(values))
    }

    fn theme(&mut self, start: Span) -> Result<Stmt, ScriptError> {
        let (name, name_span) = self.ident("имя темы и «{»: theme dark {")?;
        self.expect(Tok::BlockOpen, "«{» в конце строки: theme dark {")?;
        let mut entries = Vec::new();
        loop {
            match self.peek() {
                Some(Tok::Newline) => self.pos += 1,
                Some(Tok::BlockClose) | None => break,
                Some(_) => match self.theme_entry() {
                    Ok(e) => entries.push(e),
                    Err(e) => {
                        self.errors.push(e);
                        self.skip_line();
                    }
                },
            }
        }
        let close = self.close_block()?;
        Ok(Stmt::Theme { name, name_span, entries, span: Span::new(start.start, close + 1), close })
    }

    fn theme_entry(&mut self) -> Result<ThemeEntryAst, ScriptError> {
        const HINT: &str = "в теме пишут другие значения имён палитры и стилей: paper = #1b1d24, sunset = linear 90 #33205e #1b1d24 или style card fill paper";
        let (name, name_span) = self.ident(HINT)?;
        if name == "style" && self.peek() != Some(&Tok::Eq) {
            let Stmt::Style { name, name_span: style_name, props, insert_at, span } = self.style(name_span.start)? else {
                unreachable!("style() makes a style")
            };
            return Ok(ThemeEntryAst { name, name_span: style_name, span, value: ThemeValueAst::Style { props, insert_at } });
        }
        if self.peek() != Some(&Tok::Eq) {
            return Err(self.err(self.peek_span(), HINT));
        }
        self.pos += 1;
        if let Some(values) = self.palette_gradient()? {
            let end = values.last().map_or(name_span.end, |v| v.span.end);
            return Ok(ThemeEntryAst { name, name_span, span: Span::new(name_span.start, end), value: ThemeValueAst::Gradient(values) });
        }
        let value = self.value()?;
        Ok(ThemeEntryAst { name, name_span, span: Span::new(name_span.start, value.span.end), value: ThemeValueAst::Value(value) })
    }

    fn override_entry(&mut self) -> Result<OverrideAst, ScriptError> {
        let (node, prop, span) = self.path()?;
        self.expect(Tok::Eq, "«=»")?;
        // The words of a text are written as they are in its line: `title.content = "Купить"`.
        if prop == "content" {
            return match self.next() {
                Some(Token { tok: Tok::Str(s), span: at }) => Ok(OverrideAst { node, prop, span, value: ValueAst { kind: ValueKind::Path(s), span: at } }),
                Some(t) => Err(self.err(t.span, "после content = нужен текст в кавычках: title.content = \"Купить\"")),
                None => Err(self.err(self.peek_span(), "после content = нужен текст в кавычках: title.content = \"Купить\"")),
            };
        }
        let value = self.value()?;
        Ok(OverrideAst { node, prop, span, value })
    }

    fn pose_parameter(&mut self, start: Span) -> Result<Stmt, ScriptError> {
        let (id, _) = self.ident("имя параметра движения")?;
        let name = if matches!(self.peek(), Some(Tok::Str(_))) {
            match self.next().unwrap().tok {
                Tok::Str(s) => s,
                _ => unreachable!(),
            }
        } else {
            id.clone()
        };
        let (got, span) = self.ident("range")?;
        if got != "range" {
            return Err(self.err(span, "после имени параметра нужно range min max default n value n"));
        }
        let (min, _) = self.num("минимум параметра")?;
        let (max, _) = self.num("максимум параметра")?;
        let (word, span) = self.ident("default")?;
        if word != "default" {
            return Err(self.err(span, "нужно default — нейтральное значение"));
        }
        let (default, _) = self.num("нейтральное значение")?;
        let (word, span) = self.ident("value")?;
        if word != "value" {
            return Err(self.err(span, "нужно value — текущее значение"));
        }
        let (value, value_span) = self.num("текущее значение")?;
        let uid = self.uid()?;
        if !self.at_line_end() {
            return Err(self.err(self.peek_span(), "лишнее в конце параметра"));
        }
        let parameter = motif_core::PoseParameter { id, name, min, max, default, value };
        Ok(Stmt::Parameter { parameter, span: Span::new(start.start, value_span.end), value_span, uid })
    }

    fn param_physics(&mut self, start: Span) -> Result<Stmt, ScriptError> {
        const USAGE: &str = "physics sway from turn spring 3 0.3 gain 1";
        let (output, output_span) = self.ident(&format!("выходной параметр: {USAGE}"))?;
        let (word, span) = self.ident("from")?;
        if word != "from" {
            return Err(self.err(span, format!("после параметра нужно from и входы: {USAGE}")));
        }
        let mut inputs = Vec::new();
        let mut input_spans = Vec::new();
        while !self.at_line_end() && !self.word_is("spring") && !self.word_is("gain") {
            let (id, span) = self.ident("входной параметр")?;
            let weight = if matches!(self.peek(), Some(Tok::Num(_))) { self.num("вес входа")?.0 } else { 1.0 };
            inputs.push((id, weight));
            input_spans.push(span);
        }
        if inputs.is_empty() {
            return Err(self.err(self.peek_span(), format!("нужен хотя бы один входной параметр: {USAGE}")));
        }
        let mut spring = motif_core::Spring::default();
        let mut gain = 1.0;
        let mut end = *input_spans.last().unwrap();
        while !self.at_line_end() {
            let (word, span) = self.ident("spring или gain")?;
            match word.as_str() {
                "spring" => {
                    spring.freq = self.num("частота пружины")?.0;
                    let (damp, s) = self.num("затухание пружины")?;
                    spring.damp = damp;
                    end = s;
                }
                "gain" => {
                    let (g, s) = self.num("сила раскачки")?;
                    gain = g;
                    end = s;
                }
                _ => return Err(self.err(span, format!("ожидалось spring или gain: {USAGE}"))),
            }
        }
        let physics = motif_core::ParamPhysics { output, inputs, spring, gain };
        Ok(Stmt::Physics { physics, output_span, input_spans, span: Span::new(start.start, end.end) })
    }

    fn joystick(&mut self, start: Span) -> Result<Stmt, ScriptError> {
        let (id, _) = self.ident("имя джойстика: joystick look \"Взгляд\" x turn y nod")?;
        let name = match self.peek() {
            Some(Tok::Str(s)) => {
                let s = s.clone();
                self.pos += 1;
                s
            }
            _ => id.clone(),
        };
        let mut axis = |want: &str| -> Result<(String, Span), ScriptError> {
            let (got, span) = self.ident(want)?;
            if got != want {
                return Err(self.err(span, format!("ожидалось {want} и параметр: joystick look x turn y nod")));
            }
            self.ident("имя параметра движения")
        };
        let (x, x_span) = axis("x")?;
        let (y, y_span) = axis("y")?;
        if !self.at_line_end() {
            return Err(self.err(self.peek_span(), "лишнее в конце джойстика"));
        }
        Ok(Stmt::Joystick { joystick: motif_core::Joystick { id, name, x, y }, x_span, y_span, span: Span::new(start.start, y_span.end) })
    }

    fn pose_driver(&mut self, start: Span) -> Result<Stmt, ScriptError> {
        let (parameter, _) = self.ident("имя параметра после driver")?;
        self.expect(Tok::BlockOpen, "«{»")?;
        let mut tracks = Vec::new();
        loop {
            match self.peek() {
                Some(Tok::Newline) => self.pos += 1,
                Some(Tok::BlockClose) | None => break,
                Some(_) => tracks.push(self.track()?),
            }
        }
        let close = self.close_block()?;
        Ok(Stmt::Driver { parameter, tracks, span: Span::new(start.start, close + 1) })
    }

    fn pose_corrective(&mut self, start: Span) -> Result<Stmt, ScriptError> {
        let (id, _) = self.ident("имя корректирующей формы")?;
        let (keyword, span) = self.ident("parameters")?;
        if keyword != "parameters" {
            return Err(self.err(span, "после имени корректирующей формы нужно parameters и два параметра"));
        }
        let (x, _) = self.ident("первый параметр")?;
        let (y, _) = self.ident("второй параметр")?;
        self.expect(Tok::BlockOpen, "«{»")?;
        let mut tracks = Vec::new();
        loop {
            match self.peek() {
                Some(Tok::Newline) => self.pos += 1,
                Some(Tok::BlockClose) | None => break,
                _ => {
                    let (node, prop, span) = self.path()?;
                    let mut keys = Vec::new();
                    loop {
                        let (x, xspan) = self.num("первая координата опоры")?;
                        let (y, _) = self.num("вторая координата опоры")?;
                        self.expect(Tok::Colon, "«:» после двух координат опоры")?;
                        let value = self.value()?;
                        let keyspan = Span::new(xspan.start, value.span.end);
                        keys.push(CorrectiveKeyAst { x, y, value, span: keyspan });
                        if self.peek() == Some(&Tok::Pipe) {
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    let end = keys.last().map_or(span.end, |k| k.span.end);
                    tracks.push(CorrectiveTrackAst { node, prop, span: Span::new(span.start, end), keys });
                    if !self.at_line_end() {
                        return Err(self.err(self.peek_span(), "лишнее после опор corrective"));
                    }
                }
            }
        }
        let close = self.close_block()?;
        Ok(Stmt::Corrective { id, parameters: [x, y], tracks, span: Span::new(start.start, close + 1), close })
    }

    fn anim(&mut self, span: Span) -> Result<Stmt, ScriptError> {
        let (name, _) = self.ident("имя анимации")?;
        let duration_span = self.peek_span();
        let duration = match self.next() {
            Some(Token { tok: Tok::Seconds(v) | Tok::Num(v), .. }) => v,
            Some(t) => return Err(self.err(t.span, "ожидалась длительность, например 1.2s")),
            None => return Err(self.err(self.peek_span(), "ожидалась длительность, например 1.2s")),
        };
        let mut looping = false;
        let mut loop_span = None;
        if let Some(Tok::Ident(s)) = self.peek()
            && s == "loop"
        {
            looping = true;
            loop_span = Some(self.peek_span());
            self.pos += 1;
        }
        let uid = self.uid()?;
        self.expect(Tok::BlockOpen, "«{» в конце строки")?;
        let mut tracks = Vec::new();
        let mut events = Vec::new();
        loop {
            match self.peek() {
                Some(Tok::Newline) => self.pos += 1,
                Some(Tok::BlockClose) | None => break,
                // `event.x` would be a track of an object called «event».
                Some(Tok::Ident(w)) if w == "event" && !matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Dot)) => match self.event() {
                    Ok(e) => events.push(e),
                    Err(e) => {
                        self.errors.push(e);
                        self.skip_line();
                    }
                },
                Some(_) => match self.track() {
                    Ok(t) => tracks.push(t),
                    Err(e) => {
                        self.errors.push(e);
                        self.skip_line();
                    }
                },
            }
        }
        let close = self.close_block()?;
        Ok(Stmt::Anim { name, duration, looping, tracks, events, span, close, duration_span, loop_span, uid })
    }

    fn event(&mut self) -> Result<EventAst, ScriptError> {
        let start = self.peek_span().start;
        self.pos += 1;
        let (name, name_span) = self.ident("имя события: event шаг 0.1 0.3")?;
        let mut times = Vec::new();
        while matches!(self.peek(), Some(Tok::Num(_) | Tok::Seconds(_))) {
            times.push(self.num("время события")?);
        }
        let mut end = times.last().map_or(name_span.end, |(_, s)| s.end);
        let (mut uid, mut data, mut data_span) = (None, Vec::<(String, motif_core::EventValue, Span)>::new(), None::<Span>);
        loop {
            if let Some(id) = self.uid()? {
                end = id.1.end;
                uid = Some(id);
                continue;
            }
            let Some(Tok::Ident(key)) = self.peek().cloned() else { break };
            if !matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Eq)) {
                break;
            }
            let key_span = self.peek_span();
            self.pos += 2;
            let value = match self.next() {
                Some(Token { tok: Tok::Num(v), span }) => (motif_core::EventValue::Number(v), span),
                Some(Token { tok: Tok::Ident(w), span }) if w == "true" || w == "false" => (motif_core::EventValue::Bool(w == "true"), span),
                Some(Token { tok: Tok::Ident(w), span }) if !w.contains('{') => (motif_core::EventValue::Text(w), span),
                Some(Token { tok: Tok::Str(w), span }) => (motif_core::EventValue::Text(w), span),
                t => {
                    let at = t.map_or(key_span, |t| t.span);
                    return Err(
                        self.err(at, format!("значение «{key}» — число, true/false, слово или строка в кавычках: {key}=2, {key}=left, {key}=\"текст\""))
                    );
                }
            };
            if data.iter().any(|(k, ..)| *k == key) {
                return Err(self.err(key_span, format!("«{key}» уже есть у этого события")));
            }
            end = value.1.end;
            data_span = Some(Span::new(data_span.map_or(key_span.start, |d| d.start), value.1.end));
            data.push((key, value.0, key_span));
        }
        if !self.at_line_end() && !matches!(self.peek(), Some(Tok::BlockClose)) {
            return Err(self.err(self.peek_span(), "после имени события — времена в секундах и данные: event удар 0.3 damage=2"));
        }
        if times.is_empty() {
            return Err(self.err(name_span, "у события нет времени: event шаг 0.1 0.3"));
        }
        Ok(EventAst { name, name_span, times, uid, data, data_span, span: Span::new(start, end) })
    }

    fn machine(&mut self, span: Span) -> Result<Stmt, ScriptError> {
        let (name, name_span) = self.ident("имя машины состояний")?;
        self.expect(Tok::BlockOpen, "«{» в конце строки")?;
        let mut lines = Vec::new();
        loop {
            match self.peek() {
                Some(Tok::Newline) => self.pos += 1,
                Some(Tok::BlockClose) | None => break,
                Some(_) => match self.machine_line() {
                    Ok(l) => lines.push(l),
                    Err(e) => {
                        self.errors.push(e);
                        self.skip_line();
                    }
                },
            }
        }
        let close = self.close_block()?;
        Ok(Stmt::Machine { name, name_span, lines, span: Span::new(span.start, close + 1), close })
    }

    fn weights(&mut self, span: Span) -> Result<Stmt, ScriptError> {
        let (node, node_span) = self.ident("объект с костями: weights рука { … }")?;
        self.expect(Tok::BlockOpen, "«{» в конце строки")?;
        let mut strokes = Vec::new();
        loop {
            match self.peek() {
                Some(Tok::Newline) => self.pos += 1,
                Some(Tok::BlockClose) | None => break,
                Some(_) => match self.stroke() {
                    Ok(l) => strokes.push(l),
                    Err(e) => {
                        self.errors.push(e);
                        self.skip_line();
                    }
                },
            }
        }
        let close = self.close_block()?;
        Ok(Stmt::Weights { node, node_span, strokes, span: Span::new(span.start, close + 1), close })
    }

    fn stroke(&mut self) -> Result<StrokeAst, ScriptError> {
        let (bone, bone_span) = self.ident("кость: плечо 12 0.8 at x y …")?;
        let (radius, _) = self.num("радиус кисти")?;
        let (amount, _) = self.num("сила от -1 до 1")?;
        let (kw, kw_span) = self.ident("«at» и точки мазка")?;
        if kw != "at" {
            return Err(self.err(kw_span, "ожидалось «at» и точки мазка: плечо 12 0.8 at 10 2 14 3"));
        }
        let mut points = Vec::new();
        let mut end = kw_span.end;
        while !self.at_line_end() {
            let (x, _) = self.num("x точки")?;
            let (y, ys) = self.num("y точки")?;
            points.push((x, y));
            end = ys.end;
        }
        if points.is_empty() {
            return Err(self.err(kw_span, "у мазка нет точек"));
        }
        Ok(StrokeAst { bone, bone_span, radius, amount, points, span: Span::new(bone_span.start, end) })
    }

    fn num(&mut self, what: &str) -> Result<(f64, Span), ScriptError> {
        match self.next() {
            Some(Token { tok: Tok::Num(v) | Tok::Seconds(v), span }) => Ok((v, span)),
            Some(t) => Err(self.err(t.span, format!("ожидалось {what}"))),
            None => Err(self.err(self.peek_span(), format!("ожидалось {what}"))),
        }
    }

    fn word_is(&self, word: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(w)) if w == word)
    }

    fn machine_line(&mut self) -> Result<MachineLineAst, ScriptError> {
        use motif_core::{CondOp, InputKind};
        let start = self.peek_span().start;
        let (word, word_span) = self.ident("строка машины: input, state, listen или переход вида Idle -> Run")?;
        let line = match word.as_str() {
            "input" => {
                let (name, name_span) = self.ident("имя входа")?;
                let hint = "после имени входа: число (input speed 0), false/true (флаг) или trigger";
                let (kind, default) = match self.next() {
                    Some(Token { tok: Tok::Num(v), .. }) => (InputKind::Number, v),
                    Some(Token { tok: Tok::Ident(w), span }) => match w.as_str() {
                        "number" => match self.peek() {
                            Some(Tok::Num(v)) => {
                                let v = *v;
                                self.pos += 1;
                                (InputKind::Number, v)
                            }
                            _ => (InputKind::Number, 0.0),
                        },
                        "bool" | "false" => (InputKind::Bool, 0.0),
                        "true" => (InputKind::Bool, 1.0),
                        "trigger" => (InputKind::Trigger, 0.0),
                        _ => return Err(self.err(span, hint)),
                    },
                    Some(t) => return Err(self.err(t.span, hint)),
                    None => return Err(self.err(self.peek_span(), hint)),
                };
                let uid = self.uid()?;
                MachineLine::Input { name, name_span, kind, default, uid }
            }
            "state" => {
                let (name, name_span) = self.ident("имя состояния")?;
                let (mut anim, mut at, mut uid) = (None, None, None);
                while !self.at_line_end() {
                    if let Some(id) = self.uid()? {
                        uid = Some(id);
                        continue;
                    }
                    let (key, key_span) = self.ident("anim или at")?;
                    match key.as_str() {
                        "anim" => anim = Some(self.ident("имя анимации")?),
                        "at" => at = Some((self.num("число")?.0, self.num("число")?.0)),
                        _ => return Err(self.err(key_span, format!("у состояния нет «{key}»: anim Имя, at x y, id=…"))),
                    }
                }
                MachineLine::State { name, name_span, anim, at, uid }
            }
            "listen" if self.peek() != Some(&Tok::Arrow) => {
                let (node, node_span) = self.ident("объект: listen btn hover -> hover")?;
                let (ev, ev_span) = self.ident("событие: hover, press, click, x или y")?;
                let event = motif_core::PointerEvent::from_keyword(&ev)
                    .ok_or_else(|| self.err(ev_span, format!("нет события «{ev}»: hover (наведение), press (нажатие), click (клик), x, y (где указатель)")))?;
                if self.peek() != Some(&Tok::Arrow) {
                    return Err(self.err(self.peek_span(), "ожидалось «->» и имя входа: listen btn hover -> hover"));
                }
                self.pos += 1;
                let (input, input_span) = self.ident("имя входа после «->»")?;
                MachineLine::Listen { node, node_span, event, input, input_span }
            }
            "any" if self.word_is("at") => {
                self.pos += 1;
                MachineLine::AnyAt(self.num("число")?.0, self.num("число")?.0)
            }
            _ => {
                if self.peek() != Some(&Tok::Arrow) {
                    return Err(self.err(word_span, format!("неизвестная строка «{word}»: input, state или переход вида {word} -> Другое")));
                }
                self.pos += 1;
                let (to, to_span) = self.ident("состояние после «->»")?;
                let (mut conds, mut at_end, mut blend) = (Vec::new(), false, 0.0);
                while !self.at_line_end() {
                    let (key, key_span) = self.ident("when, at end или blend")?;
                    match key.as_str() {
                        "when" => loop {
                            let negate = self.word_is("not");
                            if negate {
                                self.pos += 1;
                            }
                            let (input, span) = self.ident("имя входа")?;
                            let (op, value) = match self.peek() {
                                Some(Tok::Cmp(op)) if !negate => {
                                    let op = CondOp::from_symbol(op).expect("the lexer makes only known comparisons");
                                    self.pos += 1;
                                    let value = match self.next() {
                                        Some(Token { tok: Tok::Num(v), .. }) => v,
                                        Some(Token { tok: Tok::Ident(w), .. }) if w == "true" => 1.0,
                                        Some(Token { tok: Tok::Ident(w), .. }) if w == "false" => 0.0,
                                        _ => return Err(self.err(span, "после сравнения нужно число")),
                                    };
                                    (op, value)
                                }
                                _ => (if negate { CondOp::Not } else { CondOp::Is }, 0.0),
                            };
                            conds.push(CondAst { input, span, op, value });
                            if !self.word_is("and") {
                                break;
                            }
                            self.pos += 1;
                        },
                        "at" => {
                            let (w, span) = self.ident("end")?;
                            if w != "end" {
                                return Err(self.err(span, "ожидалось «at end»: переход в конце анимации"));
                            }
                            at_end = true;
                        }
                        "blend" => blend = self.num("время смешивания, например 0.2s")?.0.max(0.0),
                        _ => return Err(self.err(key_span, format!("у перехода нет «{key}»: when условие, at end, blend 0.2s"))),
                    }
                }
                let from = (word != "any").then_some(word);
                MachineLine::Transition { from, from_span: word_span, to, to_span, conds, at_end, blend }
            }
        };
        if !self.at_line_end() {
            return Err(self.err(self.peek_span(), "лишнее в конце строки"));
        }
        let end = self.toks[self.pos - 1].span.end;
        Ok(MachineLineAst { line, span: Span::new(start, end) })
    }

    fn track(&mut self) -> Result<TrackAst, ScriptError> {
        let (node, prop, span) = self.path()?;
        let mut keys = Vec::new();
        loop {
            let start = self.peek_span().start;
            let time = match self.next() {
                Some(Token { tok: Tok::Num(v) | Tok::Seconds(v), .. }) => v,
                Some(t) => return Err(self.err(t.span, "ожидалось время ключа, например 0.6")),
                None => return Err(self.err(self.peek_span(), "ожидалось время ключа")),
            };
            self.expect(Tok::Colon, "«:» после времени ключа")?;
            let time_span = Span::new(start, self.toks[self.pos - 2].span.end);
            let value = self.value()?;
            let mut end = value.span.end;
            let mut ease_span = None;
            let ease = match self.peek() {
                Some(Tok::Ident(_)) => {
                    let (e, span) = self.ident("кривая")?;
                    end = span.end;
                    let ease = match motif_core::Ease::from_keyword(&e) {
                        Some(ease) => ease,
                        None if e == "cubic" => {
                            // cubic x1 y1 x2 y2: the two handles of a custom curve.
                            let mut c = [0.0; 4];
                            for v in &mut c {
                                match self.next() {
                                    Some(Token { tok: Tok::Num(n), span }) => {
                                        *v = n;
                                        end = span.end;
                                    }
                                    _ => return Err(self.err(span, "после cubic нужны четыре числа: cubic 0.4 0 0.2 1")),
                                }
                            }
                            if !(0.0..=1.0).contains(&c[0]) || !(0.0..=1.0).contains(&c[2]) {
                                return Err(self.err(span, "у cubic первое и третье число (время ручек) от 0 до 1"));
                            }
                            motif_core::Ease::Cubic(c)
                        }
                        None if e == "steps" => match self.next() {
                            Some(Token { tok: Tok::Num(n), span }) if n >= 1.0 && n.fract() == 0.0 && n <= 1000.0 => {
                                end = span.end;
                                motif_core::Ease::Steps(n as u32)
                            }
                            _ => return Err(self.err(span, "после steps нужно целое число шагов, например steps 4")),
                        },
                        None => {
                            return Err(self.err(
                                span,
                                format!("неизвестная кривая «{e}»: linear, ease, ease-in, ease-out, ease-in-out, hold, spring, ease-out-bounce и другие из easings.net, cubic, steps"),
                            ));
                        }
                    };
                    ease_span = Some(Span::new(span.start, end));
                    Some(ease)
                }
                _ => None,
            };
            keys.push(KeyAst { time, value, ease, span: Span::new(start, end), time_span, ease_span });
            if self.peek() == Some(&Tok::Pipe) {
                self.pos += 1;
            } else {
                break;
            }
        }
        if !self.at_line_end() {
            return Err(self.err(self.peek_span(), "ожидалось «|» между ключами или конец строки"));
        }
        Ok(TrackAst { node, prop, span, keys })
    }
}
