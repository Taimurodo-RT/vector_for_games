//! State machines: animations as states, switched by transitions whose conditions read inputs
//! that the game sets (a flag, a number, a one-shot trigger).

use crate::{Document, IdKind, Prop};
use kurbo::Point;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    Bool,
    Number,
    /// Fires once: true for the step it is fired in, then false again.
    Trigger,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub name: String,
    pub kind: InputKind,
    /// The starting value; 0 or 1 for a flag, 0 for a trigger.
    pub default: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub name: String,
    /// The animation the state plays; for a blend state the first of its animations, so a
    /// player that does not know blends still plays something sensible.
    pub anim: String,
    /// Where the state's box sits in the editor graph.
    pub pos: Option<(f64, f64)>,
    /// `state Move blend speed Walk 0 Run 1`: the state mixes several animations by a number.
    pub blend: Option<StateBlend>,
}

impl State {
    /// A state that plays one animation.
    pub fn plays(name: &str, anim: &str) -> State {
        State { name: name.into(), anim: anim.into(), pos: None, blend: None }
    }

    /// Every animation the state plays.
    pub fn anims(&self) -> Vec<&str> {
        match &self.blend {
            Some(b) => b.points.iter().map(|(a, _)| a.as_str()).collect(),
            None => vec![self.anim.as_str()],
        }
    }
}

/// Blending by a number, like Godot's BlendSpace1D and Rive's blend states: each animation sits
/// at a value of a number input; at a value between two of them both play at once, mixed by how
/// close the value is to each. All play on the state's one clock, so cycles of the same length
/// stay in step (a walk and a run of 0.8 s put their feet down together).
#[derive(Clone, Debug, PartialEq)]
pub struct StateBlend {
    /// The number input that picks the mix.
    pub input: String,
    /// Animations and their values, sorted by value.
    pub points: Vec<(String, f64)>,
}

impl StateBlend {
    /// The two neighbouring points at `value` and how far it is from the first to the second
    /// (0 is all the first). Outside the points the nearest one plays alone.
    pub fn pair(&self, value: f64) -> Option<(usize, usize, f64)> {
        let last = self.points.len().checked_sub(1)?;
        if value <= self.points[0].1 {
            return Some((0, 0, 0.0));
        }
        if value >= self.points[last].1 {
            return Some((last, last, 0.0));
        }
        let i = self.points.windows(2).position(|w| value < w[1].1).unwrap_or(last - 1);
        let (a, b) = (self.points[i].1, self.points[i + 1].1);
        Some((i, i + 1, if b - a > 1e-12 { (value - a) / (b - a) } else { 0.0 }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondOp {
    /// A flag is on, or a trigger fired.
    Is,
    /// A flag is off.
    Not,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CondOp {
    pub const COMPARE: [CondOp; 6] = [CondOp::Gt, CondOp::Ge, CondOp::Lt, CondOp::Le, CondOp::Eq, CondOp::Ne];

    pub fn symbol(self) -> &'static str {
        match self {
            CondOp::Is => "",
            CondOp::Not => "not",
            CondOp::Eq => "==",
            CondOp::Ne => "!=",
            CondOp::Lt => "<",
            CondOp::Le => "<=",
            CondOp::Gt => ">",
            CondOp::Ge => ">=",
        }
    }

    pub fn from_symbol(s: &str) -> Option<Self> {
        Self::COMPARE.into_iter().find(|o| o.symbol() == s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cond {
    pub input: String,
    pub op: CondOp,
    /// What a number is compared with (unused for `Is` and `Not`).
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    /// The state it leaves, or `None` for `any`: from whatever state is playing.
    pub from: Option<usize>,
    pub to: usize,
    /// All must hold.
    pub conds: Vec<Cond>,
    /// Wait until the animation of the state has played to its end.
    pub at_end: bool,
    /// Seconds over which the old animation fades into the new one.
    pub blend: f64,
}

/// What a pointer listener watches on its object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerEvent {
    /// A flag that is on while the pointer is over the object.
    Hover,
    /// A flag that is on while the button, pressed on the object, is held.
    Press,
    /// Released on the object it was pressed on: fires a trigger, flips a flag, adds 1 to a number.
    Click,
    /// Where the pointer is across the object, 0 at the left edge and 1 at the right.
    X,
    /// Where the pointer is down the object, 0 at the top and 1 at the bottom.
    Y,
}

impl PointerEvent {
    pub const ALL: [PointerEvent; 5] = [PointerEvent::Hover, PointerEvent::Press, PointerEvent::Click, PointerEvent::X, PointerEvent::Y];

    pub fn keyword(self) -> &'static str {
        match self {
            PointerEvent::Hover => "hover",
            PointerEvent::Press => "press",
            PointerEvent::Click => "click",
            PointerEvent::X => "x",
            PointerEvent::Y => "y",
        }
    }

    pub fn from_keyword(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.keyword() == s)
    }

    /// The kinds of input the event can drive.
    pub fn fits(self, kind: InputKind) -> bool {
        match self {
            PointerEvent::Hover | PointerEvent::Press => kind == InputKind::Bool,
            PointerEvent::Click => true,
            PointerEvent::X | PointerEvent::Y => kind == InputKind::Number,
        }
    }
}

/// `listen btn hover -> hover`: the pointer on an object drives an input, so a button reacts by
/// itself in the editor preview and in a game that passes the pointer to the machine.
#[derive(Clone, Debug, PartialEq)]
pub struct Listener {
    pub node: String,
    pub event: PointerEvent,
    pub input: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub name: String,
    pub inputs: Vec<Input>,
    pub listeners: Vec<Listener>,
    /// The first state is where the machine starts.
    pub states: Vec<State>,
    pub transitions: Vec<Transition>,
    /// Where the `any` box sits in the editor graph.
    pub any_pos: Option<(f64, f64)>,
    /// `machine Arms layer Hero`: the machine plays on top of machine Hero, at the same time.
    /// Its animations override what they key (arms shoot while the legs run); everything else
    /// stays as Hero poses it. It reads Hero's inputs of the same names.
    pub layer: Option<String>,
}

impl Machine {
    pub fn input(&self, name: &str) -> Option<usize> {
        self.inputs.iter().position(|i| i.name == name)
    }

    pub fn state(&self, name: &str) -> Option<usize> {
        self.states.iter().position(|s| s.name == name)
    }
}

/// A running copy of a machine: what state it is in, how far its animation has played, and the
/// values of the inputs.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, PartialEq)]
pub struct MachinePlayer {
    pub state: usize,
    pub time: f64,
    /// The state being blended out, and its time.
    pub prev: Option<(usize, f64)>,
    pub blend_time: f64,
    pub blend: f64,
    pub values: Vec<f64>,
    /// Springs, jiggling bones and soft bodies, stepped as the machine plays.
    pub sim: Option<crate::SimState>,
    /// Whether the pointer button was down at the last [`pointer`](Self::pointer) call.
    pub down: bool,
    /// The listened objects the held button was pressed on.
    pub grab: Vec<String>,
    /// The animation events passed in the last [`advance`](Self::advance), in order, with
    /// those of the layers after the machine's own.
    pub events: Vec<String>,
    /// The current state has just begun: its events at 0 are still to come.
    fresh: bool,
    /// The machines layered on top of this one (`machine Arms layer Hero`), in the order of the
    /// script, each with its own state and time.
    pub layers: Vec<MachinePlayer>,
}

impl MachinePlayer {
    pub fn new(m: &Machine) -> Self {
        MachinePlayer {
            state: 0,
            time: 0.0,
            prev: None,
            blend_time: 0.0,
            blend: 0.0,
            values: m.inputs.iter().map(|i| i.default).collect(),
            sim: None,
            down: false,
            grab: Vec::new(),
            events: Vec::new(),
            fresh: true,
            layers: Vec::new(),
        }
    }

    /// Sets an input of the machine and the same-named input of every layer.
    fn set_shared(&mut self, m: &Machine, doc: &Document, input: &str, value: f64) {
        if let Some(i) = m.input(input) {
            self.values[i] = value;
        }
        for (layer, lm) in self.layers.iter_mut().zip(doc.layers_of(&m.name)) {
            layer.values.resize(lm.inputs.len(), 0.0);
            if let Some(i) = lm.input(input) {
                layer.values[i] = value;
            }
        }
    }

    /// Makes one player for every layer of `m`, and gives the layers the machine's input values
    /// by name.
    fn sync_layers(&mut self, m: &Machine, doc: &Document) {
        let layers = doc.layers_of(&m.name);
        self.layers.truncate(layers.len());
        while self.layers.len() < layers.len() {
            self.layers.push(MachinePlayer::new(layers[self.layers.len()]));
        }
        for (k, input) in m.inputs.iter().enumerate() {
            let v = self.values.get(k).copied().unwrap_or(input.default);
            for (layer, lm) in self.layers.iter_mut().zip(&layers) {
                layer.values.resize(lm.inputs.len(), 0.0);
                if let Some(i) = lm.input(&input.name) {
                    layer.values[i] = v;
                }
            }
        }
    }

    pub fn set(&mut self, m: &Machine, input: &str, value: f64) {
        if let Some(i) = m.input(input) {
            self.values[i] = value;
        }
    }

    /// [`set`](Self::set) that also reaches the layers' inputs of the same name at once (the
    /// next [`advance`](Self::advance) does that anyway).
    pub fn set_with_layers(&mut self, m: &Machine, doc: &Document, input: &str, value: f64) {
        self.sync_layers(m, doc);
        self.set_shared(m, doc, input, value);
    }

    /// Fires a trigger (or sets a flag): the next [`advance`](Self::advance) sees it.
    pub fn fire(&mut self, m: &Machine, input: &str) {
        self.set(m, input, 1.0);
    }

    /// Passes the pointer to the machine's listeners: `at` is where it is in artboard space
    /// (`None` off the artboard view), `down` whether the main button is held, `doc` the document
    /// as it is shown now. Call it before [`advance`](Self::advance) every frame.
    pub fn pointer(&mut self, m: &Machine, doc: &Document, at: Option<Point>, down: bool) {
        self.values.resize(m.inputs.len(), 0.0);
        let over = |node: &str| at.is_some_and(|p| doc.index_of(node).is_some_and(|i| doc.hits_tree(i, p)));
        let pressed = down && !self.down;
        let released = !down && self.down;
        if pressed {
            self.grab = m.listeners.iter().filter(|l| over(&l.node)).map(|l| l.node.clone()).collect();
            self.grab.dedup();
        }
        for l in &m.listeners {
            let Some(i) = m.input(&l.input) else { continue };
            let held = self.grab.contains(&l.node);
            match l.event {
                PointerEvent::Hover => self.values[i] = f64::from(u8::from(over(&l.node))),
                PointerEvent::Press => self.values[i] = f64::from(u8::from(down && held)),
                PointerEvent::Click => {
                    if released && held && over(&l.node) {
                        self.values[i] = match m.inputs[i].kind {
                            InputKind::Trigger => 1.0,
                            InputKind::Bool => f64::from(u8::from(self.values[i] == 0.0)),
                            InputKind::Number => self.values[i] + 1.0,
                        };
                    }
                }
                PointerEvent::X | PointerEvent::Y => {
                    // Follows the pointer over the object, and keeps following a drag that began on it.
                    let (Some(p), Some(b)) = (at, doc.index_of(&l.node).and_then(|n| doc.world_bounds(n))) else { continue };
                    if over(&l.node) || (down && held) {
                        let u = if l.event == PointerEvent::X { (p.x - b.x0) / b.width().max(1e-9) } else { (p.y - b.y0) / b.height().max(1e-9) };
                        self.values[i] = (u.clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
                    }
                }
            }
        }
        if released {
            self.grab.clear();
        }
        self.down = down;
    }

    /// This play moved into machine `new` of scene `now`, a changed version of machine `old` of
    /// scene `was` (saved again while the game runs). The state, its time and the blend go on,
    /// found by their hidden id, else by name (a machine of one state keeps playing it); inputs
    /// keep their values the same way; springs, ropes and particles keep moving. A state that
    /// is gone starts the machine again.
    pub fn carried(&self, old: &Machine, was: &Document, new: &Machine, now: &Document) -> MachinePlayer {
        let find = |kind: IdKind, name: &str, look: &dyn Fn(&str) -> Option<usize>| {
            let by_id = was.ids.get(kind, &old.name, name).and_then(|id| now.ids.name_of(kind, &new.name, id)).and_then(look);
            by_id.or_else(|| look(name))
        };
        let state = |k: usize| {
            let name = old.states.get(k)?.name.as_str();
            find(IdKind::State, name, &|n| new.state(n)).or((old.states.len() == 1 && new.states.len() == 1).then_some(0))
        };
        let mut p = MachinePlayer::new(new);
        for (i, input) in old.inputs.iter().enumerate() {
            if let (Some(j), Some(v)) = (find(IdKind::Input, &input.name, &|n| new.input(n)), self.values.get(i)) {
                p.values[j] = *v;
            }
        }
        (p.down, p.grab) = (self.down, self.grab.clone());
        if let Some(k) = state(self.state) {
            (p.state, p.time, p.fresh) = (k, self.time, self.fresh);
            if let Some((prev, t)) = self.prev.and_then(|(k, t)| state(k).map(|k| (k, t))) {
                (p.prev, p.blend_time, p.blend) = (Some((prev, t)), self.blend_time, self.blend);
            }
        }
        if let (Some(sim), true) = (&self.sim, now.has_sim()) {
            p.sim = Some(sim.carried(was, &p.keys(new, now)));
        }
        p
    }

    /// Jumps straight to `state`, without a blend.
    pub fn jump(&mut self, state: usize) {
        self.state = state;
        self.time = 0.0;
        self.prev = None;
        self.fresh = true;
    }

    fn holds(&self, m: &Machine, c: &Cond) -> bool {
        let Some(i) = m.input(&c.input) else { return false };
        let v = self.values.get(i).copied().unwrap_or(0.0);
        match c.op {
            CondOp::Is => v != 0.0,
            CondOp::Not => v == 0.0,
            CondOp::Eq => (v - c.value).abs() < 1e-9,
            CondOp::Ne => (v - c.value).abs() >= 1e-9,
            CondOp::Lt => v < c.value,
            CondOp::Le => v <= c.value,
            CondOp::Gt => v > c.value,
            CondOp::Ge => v >= c.value,
        }
    }

    /// The transition that would be taken now: those of the current state first, then `any`.
    pub fn ready(&self, m: &Machine, doc: &Document) -> Option<usize> {
        let ended = self.leading_anim(m, self.state).and_then(|a| doc.animation(a)).is_none_or(|a| self.time >= a.duration - 1e-9);
        let ok = |t: &Transition| (!t.at_end || ended) && t.conds.iter().all(|c| self.holds(m, c));
        let own = m.transitions.iter().position(|t| t.from == Some(self.state) && ok(t));
        own.or_else(|| m.transitions.iter().position(|t| t.from.is_none() && t.to != self.state && ok(t)))
    }

    /// Moves time on by `dt` seconds and takes at most one transition. Triggers are used up.
    /// Returns the transition taken.
    pub fn advance(&mut self, m: &Machine, doc: &Document, dt: f64) -> Option<usize> {
        if m.states.is_empty() {
            return None;
        }
        self.pass(m, doc, dt);
        let taken = self.settle(m, doc);
        if doc.has_sim() {
            let keys = self.keys(m, doc);
            self.simulate(doc, &keys, dt);
        } else {
            self.sim = None;
        }
        taken
    }

    /// The first part of [`advance`](Self::advance): plays the state's animation and the blend on
    /// by `dt`, without transitions or the simulation. Returns the events passed, each with how
    /// long after the start of the step it falls (their names are also left in `events`).
    pub fn pass(&mut self, m: &Machine, doc: &Document, dt: f64) -> Vec<(crate::AnimEvent, f64)> {
        if m.states.is_empty() {
            return Vec::new();
        }
        self.state = self.state.min(m.states.len() - 1);
        self.values.resize(m.inputs.len(), 0.0);
        let from = if self.fresh { -1e-9 } else { self.time };
        self.fresh = false;
        let start = self.time;
        self.time += dt;
        let passed: Vec<(crate::AnimEvent, f64)> = self
            .leading_anim(m, self.state)
            .and_then(|a| doc.animation(a))
            .map_or_else(Vec::new, |a| a.events_passed(from, self.time).into_iter().map(|(at, e)| (e.clone(), (at - start).max(0.0))).collect());
        self.events = passed.iter().map(|(e, _)| e.name.clone()).collect();
        if let Some((_, t)) = &mut self.prev {
            *t += dt;
        }
        self.blend_time += dt;
        if self.blend_time >= self.blend {
            self.prev = None;
        }
        let mut passed = passed;
        self.sync_layers(m, doc);
        for (layer, lm) in self.layers.iter_mut().zip(doc.layers_of(&m.name)) {
            passed.extend(layer.pass(lm, doc, dt));
            self.events.extend(layer.events.iter().cloned());
        }
        passed
    }

    /// The second part of [`advance`](Self::advance): takes at most one transition and uses up
    /// the triggers. Returns the transition taken.
    pub fn settle(&mut self, m: &Machine, doc: &Document) -> Option<usize> {
        if m.states.is_empty() {
            return None;
        }
        for (layer, lm) in self.layers.iter_mut().zip(doc.layers_of(&m.name)) {
            layer.settle(lm, doc);
        }
        let taken = self.ready(m, doc);
        if let Some(k) = taken {
            let t = &m.transitions[k];
            self.prev = (t.blend > 0.0).then_some((self.state, self.time));
            self.blend = t.blend;
            self.blend_time = 0.0;
            self.state = t.to;
            self.time = 0.0;
            self.fresh = true;
        }
        for (v, input) in self.values.iter_mut().zip(&m.inputs) {
            if input.kind == InputKind::Trigger {
                *v = 0.0;
            }
        }
        taken
    }

    /// The last part of [`advance`](Self::advance): steps springs, ropes and soft bodies on by
    /// `dt` towards `keys`, the pose the machine gives now ([`keys`](Self::keys)).
    pub fn simulate(&mut self, doc: &Document, keys: &Document, dt: f64) {
        if doc.has_sim() {
            match &mut self.sim {
                Some(s) if s.fits(doc) => s.advance(keys, dt),
                sim => *sim = Some(crate::SimState::new(keys)),
            }
        } else {
            self.sim = None;
        }
    }

    /// How far the blend into the current state has got, from 0 to 1 (1 when there is none).
    pub fn blend_amount(&self) -> f64 {
        if self.prev.is_some() && self.blend > 0.0 { (self.blend_time / self.blend).clamp(0.0, 1.0) } else { 1.0 }
    }

    /// The document posed by the current state, mixed with the previous one during a blend,
    /// with bones solved, shapes bent and the simulation applied.
    pub fn pose(&self, m: &Machine, doc: &Document) -> Document {
        let keys = self.keys(m, doc);
        match &self.sim {
            Some(s) if s.fits(doc) => s.apply(&keys),
            _ => {
                let mut out = keys;
                out.rig();
                out
            }
        }
    }

    /// The value of a number input now (0 when there is no such input).
    pub fn value(&self, m: &Machine, input: &str) -> f64 {
        m.input(input).and_then(|i| self.values.get(i).copied()).unwrap_or(0.0)
    }

    /// The animation of `state` that leads now: its own one, or the one of a blend state with
    /// the larger share. Its length decides `at end` and its events are the ones that fire.
    pub fn leading_anim<'m>(&self, m: &'m Machine, state: usize) -> Option<&'m str> {
        let s = m.states.get(state)?;
        match &s.blend {
            Some(b) => {
                let (i, j, w) = b.pair(self.value(m, &b.input))?;
                Some(b.points[if w < 0.5 { i } else { j }].0.as_str())
            }
            None => Some(s.anim.as_str()),
        }
    }

    /// The keys of `state` at its time `t`: its animation, or the mix of a blend state. A layer
    /// (`on_top`) poses over `doc` as the machine below left it: only what its animations key.
    fn state_keys(&self, m: &Machine, doc: &Document, state: usize, t: f64, on_top: bool) -> Document {
        let pose = |name: &str| match doc.animation(name) {
            Some(a) if on_top && !a.tracks.iter().any(|t| t.prop == Prop::Parameter) => {
                // Parameters again would undo what the machine below keyed over their drivers.
                let mut out = doc.clone();
                a.apply_node_keys(&mut out, t);
                out
            }
            Some(a) => a.keys_at(doc, t),
            None => doc.clone(),
        };
        let Some(s) = m.states.get(state) else { return doc.clone() };
        let Some(b) = &s.blend else { return pose(&s.anim) };
        let Some((i, j, w)) = b.pair(self.value(m, &b.input)) else { return doc.clone() };
        let (a, c) = (b.points[i].0.as_str(), b.points[j].0.as_str());
        if i == j || w <= 0.0 {
            return pose(a);
        }
        if w >= 1.0 {
            return pose(c);
        }
        mix_keys(&animated_props(doc, &[a, c]), pose(a), pose(c), w)
    }

    /// The keys of the current state, mixed with the previous one during a blend, then the
    /// layers on top, before `rig`.
    pub fn keys(&self, m: &Machine, doc: &Document) -> Document {
        let mut out = self.own_keys(m, doc, doc, false);
        for (layer, lm) in self.layers.iter().zip(doc.layers_of(&m.name)) {
            out = layer.own_keys(lm, doc, &out, true);
        }
        out
    }

    /// The keys of this machine alone over `base`; `doc` is the scene with the animations.
    fn own_keys(&self, m: &Machine, doc: &Document, base: &Document, on_top: bool) -> Document {
        let out = self.state_keys(m, base, self.state, self.time, on_top);
        let w = self.blend_amount();
        let Some((prev, prev_t)) = self.prev.filter(|_| w < 1.0) else {
            return out;
        };
        let old = self.state_keys(m, base, prev, prev_t, on_top);
        let anims: Vec<&str> = [prev, self.state].into_iter().filter_map(|s| m.states.get(s)).flat_map(State::anims).collect();
        mix_keys(&animated_props(doc, &anims), old, out, w)
    }
}

/// Every property the animations `anims` of `doc` key, once.
fn animated_props(doc: &Document, anims: &[&str]) -> Vec<(String, Prop)> {
    let mut props: Vec<(String, Prop)> =
        anims.iter().filter_map(|a| doc.animation(a)).flat_map(|a| a.tracks.iter().map(|t| (t.node.clone(), t.prop))).collect();
    props.sort_unstable();
    props.dedup();
    props
}

/// `old` mixed into `out` by `w` (0 is all `old`) on the properties `props`: parameters first,
/// so what they drive follows, then every other keyed property; outlines blend their shapes and
/// visibility switches halfway.
fn mix_keys(props: &[(String, Prop)], mut old: Document, mut out: Document, w: f64) -> Document {
    {
        let props: Vec<(&str, Prop)> = props.iter().map(|(n, p)| (n.as_str(), *p)).collect();
        let mut target = out.clone();
        old.forms_all();
        target.forms_all();
        for &(node, prop) in props.iter().filter(|(_, p)| *p == Prop::Parameter) {
            if let (Some(a), Some(b)) = (old.animated_value(node, prop), out.animated_value(node, prop)) {
                out.set_animated_value(node, prop, a.lerp(b, w));
            }
        }
        out.apply_parameters();
        for (node, prop) in props.into_iter().filter(|(_, p)| *p != Prop::Parameter) {
            if prop == Prop::Contour {
                if let (Some(a), Some(b), Some(i)) = (old.node(node), target.node(node), out.index_of(node)) {
                    let path = crate::forms::blend_forms(&a.editable_path(), &b.editable_path(), w);
                    if let Some(forms) = &mut out.nodes[i].forms {
                        forms.shapes.push(path);
                        forms.amount = forms.shapes.len() as f64;
                        forms.mix = None;
                    }
                }
            } else if let (Some(a), Some(b)) = (old.animated_value(node, prop), target.animated_value(node, prop)) {
                let value = if prop == Prop::Visible { if w < 0.5 { a } else { b } } else { a.lerp(b, w) };
                out.set_animated_value(node, prop, value);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Animation, Artboard, Ease, Keyframe, Node, ShapeKind, Track, Value};

    fn doc() -> Document {
        let mut d = Document::new(Artboard::default());
        d.nodes.push(Node::new("b", ShapeKind::Rect));
        let anim = |name: &str, x: f64, looping: bool| Animation {
            name: name.into(),
            duration: 1.0,
            looping,
            tracks: vec![Track {
                node: "b".into(),
                prop: Prop::X,
                keys: vec![Keyframe { time: 0.0, value: Value::Num(x), ease: Ease::Linear }, Keyframe { time: 1.0, value: Value::Num(x), ease: Ease::Linear }],
            }],
            events: Vec::new(),
        };
        d.animations = vec![anim("Idle", 0.0, true), anim("Run", 100.0, true), anim("Jump", 50.0, false)];
        d
    }

    fn machine() -> Machine {
        let st = |n: &str| State::plays(n, n);
        Machine {
            name: "M".into(),
            inputs: vec![
                Input { name: "speed".into(), kind: InputKind::Number, default: 0.0 },
                Input { name: "jump".into(), kind: InputKind::Trigger, default: 0.0 },
            ],
            listeners: Vec::new(),
            states: vec![st("Idle"), st("Run"), st("Jump")],
            transitions: vec![
                Transition { from: Some(0), to: 1, conds: vec![Cond { input: "speed".into(), op: CondOp::Gt, value: 0.5 }], at_end: false, blend: 0.5 },
                Transition { from: Some(1), to: 0, conds: vec![Cond { input: "speed".into(), op: CondOp::Le, value: 0.5 }], at_end: false, blend: 0.0 },
                Transition { from: None, to: 2, conds: vec![Cond { input: "jump".into(), op: CondOp::Is, value: 0.0 }], at_end: false, blend: 0.0 },
                Transition { from: Some(2), to: 0, conds: vec![], at_end: true, blend: 0.0 },
            ],
            any_pos: None,
            layer: None,
        }
    }

    #[test]
    fn events_fire_as_states_play() {
        let mut d = doc();
        let ev = |name: &str, time| crate::AnimEvent { name: name.into(), time, ..Default::default() };
        d.animations[1].events = vec![ev("step", 0.0), ev("step", 0.5)];
        d.animations[2].events = vec![ev("land", 1.0)];
        let m = machine();
        let mut p = MachinePlayer::new(&m);
        p.set(&m, "speed", 1.0);
        p.advance(&m, &d, 0.1);
        assert!(p.events.is_empty(), "Idle has none; Run only begins");
        p.advance(&m, &d, 0.1);
        assert_eq!(p.events, ["step"], "Run's event at 0 fires on the first step in it");
        p.advance(&m, &d, 0.3);
        assert!(p.events.is_empty());
        p.advance(&m, &d, 0.2);
        assert_eq!(p.events, ["step"], "0.5");
        p.advance(&m, &d, 0.5);
        assert_eq!(p.events, ["step"], "1.0 is the next pass's 0");
        p.fire(&m, "jump");
        p.advance(&m, &d, 0.1);
        p.advance(&m, &d, 0.95);
        assert!(p.events.is_empty());
        p.advance(&m, &d, 0.1);
        assert_eq!(p.events, ["land"]);
    }

    #[test]
    fn switches_blends_and_uses_up_triggers() {
        let (d, m) = (doc(), machine());
        let mut p = MachinePlayer::new(&m);
        assert_eq!(p.advance(&m, &d, 0.1), None);
        p.set(&m, "speed", 1.0);
        assert_eq!(p.advance(&m, &d, 0.1), Some(0));
        assert_eq!(p.state, 1);
        p.advance(&m, &d, 0.25);
        let x = p.pose(&m, &d).nodes[0].x;
        assert!((x - 50.0).abs() < 1e-6, "half way through the blend: {x}");
        p.advance(&m, &d, 0.3);
        assert_eq!(p.pose(&m, &d).nodes[0].x, 100.0);

        p.fire(&m, "jump");
        assert_eq!(p.advance(&m, &d, 0.1), Some(2));
        assert_eq!(p.values[1], 0.0, "the trigger is used up");
        p.advance(&m, &d, 0.5);
        assert_eq!(p.state, 2, "waits for the end of Jump");
        p.advance(&m, &d, 0.6);
        assert_eq!(p.state, 0);
        // `any` never restarts the state that is already playing.
        p.set(&m, "speed", 0.0);
        p.fire(&m, "jump");
        p.advance(&m, &d, 0.1);
        p.fire(&m, "jump");
        p.advance(&m, &d, 0.1);
        assert_eq!((p.state, p.time > 0.05), (2, true));
    }

    #[test]
    fn springs_smooth_a_switch_while_the_machine_plays() {
        let (mut d, m) = (doc(), machine());
        d.nodes[0].spring = Some(crate::Spring { freq: 2.0, damp: 0.3 });
        let mut p = MachinePlayer::new(&m);
        p.advance(&m, &d, 0.0);
        p.set(&m, "speed", 1.0);
        p.advance(&m, &d, 0.0);
        // Run snaps x to 100 after its blend, but the spring follows over time.
        let mut xs = Vec::new();
        for _ in 0..120 {
            p.advance(&m, &d, 1.0 / 60.0);
            xs.push(p.pose(&m, &d).nodes[0].x);
        }
        assert!(xs[5] < 20.0, "{}", xs[5]);
        assert!(xs.iter().cloned().fold(f64::MIN, f64::max) > 101.0, "overshoots");
    }

    #[test]
    fn pointer_listeners_drive_inputs() {
        let mut d = doc();
        let b = &mut d.nodes[0];
        (b.x, b.y, b.width, b.height) = (100.0, 50.0, 100.0, 40.0);
        let flag = |n: &str| Input { name: n.into(), kind: InputKind::Bool, default: 0.0 };
        let listen = |event, input: &str| Listener { node: "b".into(), event, input: input.into() };
        let mut m = machine();
        m.inputs.extend([flag("hover"), flag("press"), flag("on")]);
        m.listeners = vec![
            listen(PointerEvent::Hover, "hover"),
            listen(PointerEvent::Press, "press"),
            listen(PointerEvent::Click, "jump"),
            listen(PointerEvent::Click, "on"),
            listen(PointerEvent::X, "speed"),
        ];
        let mut p = MachinePlayer::new(&m);
        let v = |p: &MachinePlayer, n: &str| p.values[m.input(n).unwrap()];
        p.pointer(&m, &d, Some(Point::new(10.0, 10.0)), false);
        assert_eq!((v(&p, "hover"), v(&p, "speed")), (0.0, 0.0));
        // Over the right quarter of the rect (it spans 50..150).
        p.pointer(&m, &d, Some(Point::new(125.0, 50.0)), false);
        assert_eq!((v(&p, "hover"), v(&p, "press"), v(&p, "speed")), (1.0, 0.0, 0.75));
        p.pointer(&m, &d, Some(Point::new(125.0, 50.0)), true);
        assert_eq!(v(&p, "press"), 1.0);
        // Dragged off: still pressed, x follows the drag and stops at the edge.
        p.pointer(&m, &d, Some(Point::new(300.0, 50.0)), true);
        assert_eq!((v(&p, "hover"), v(&p, "press"), v(&p, "speed")), (0.0, 1.0, 1.0));
        // Released off the object: no click.
        p.pointer(&m, &d, Some(Point::new(300.0, 50.0)), false);
        assert_eq!((v(&p, "press"), v(&p, "jump"), v(&p, "on")), (0.0, 0.0, 0.0));
        // A click: the trigger fires and the flag flips; a second click flips it back.
        for _ in 0..2 {
            p.pointer(&m, &d, Some(Point::new(100.0, 50.0)), true);
            p.pointer(&m, &d, Some(Point::new(100.0, 50.0)), false);
        }
        assert_eq!((v(&p, "jump"), v(&p, "on")), (1.0, 0.0));
        assert_eq!(p.advance(&m, &d, 0.1), Some(2), "the click jumps");
        // A press that starts outside does not count.
        p.pointer(&m, &d, Some(Point::new(10.0, 10.0)), true);
        p.pointer(&m, &d, Some(Point::new(100.0, 50.0)), true);
        assert_eq!(v(&p, "press"), 0.0);
    }
}
