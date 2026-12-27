//! A Motif scene playing in a game, with no engine and no window: the board, the machine that
//! drives it, its inputs, sides and events, and the frame to draw. Games link it as a library
//! (Forge does); the Godot addon `MotifSprite` is built on it.
//!
//! Time comes only from the game: [`Player::advance`] moves it by the `dt` it is given, and the
//! player never reads a clock. A lone animation plays as a machine of one state, so it gets the
//! same events and simulation.
//!
//! The machine moves in fixed steps of [`TICK`] (1/60 s, the frames Motif simulates and bakes
//! by): transitions are taken and springs, ropes and soft bodies are stepped only at the end of a
//! whole step, so the same game time gives the same play at 30, 60 or 144 frames a second, and
//! the same `dt` sequence always gives the same state. Between steps the pose is shown as far as
//! the time has got, so the picture moves on every frame. `advance(0)` changes nothing.

pub use motif_core::EventValue;
use motif_core::kurbo::{Affine, PathEl, Point, Rect};
use motif_core::{AnimEvent, Document, IdKind, Machine, MachinePlayer, SIM_FPS, State};
use motif_render::CpuOptions;
#[cfg(feature = "mesh")]
use motif_render::mesh::{Cutter, Piece};
use std::sync::Arc;
use tiny_skia::Pixmap;

/// The fixed step the machine and its simulation move by, in seconds.
pub const TICK: f64 = 1.0 / SIM_FPS;

/// The version of [`PlayerState`]'s layout: a state saved by another version is refused.
pub const STATE_FORMAT: u32 = 1;

/// Everything a playing scene keeps between frames, for a game save: the state and its time,
/// the inputs, the pointer, springs, ropes, soft bodies, particles, the side faced and the
/// seed. The scene itself is not in it: it is loaded back into a player of the same scene with
/// [`Player::load_state`], and plays on exactly as it would have.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlayerState {
    format: u32,
    /// The machine it was saved from, its states and inputs: a state of another one is refused.
    machine: String,
    states: usize,
    inputs: usize,
    run: MachinePlayer,
    rest: f64,
    base: f64,
    told: Vec<(String, f64)>,
    side: Option<usize>,
    seed: u64,
}

impl PlayerState {
    /// The state as bytes to write into a save (JSON, floats to the bit).
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a player state is plain data")
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<PlayerState, String> {
        serde_json::from_slice(bytes).map_err(|e| format!("сохранённое состояние не читается: {e}"))
    }
}

#[derive(Debug)]
pub struct Player {
    doc: Document,
    /// The board played, by its place among the scene's boards.
    board: usize,
    /// Whether an animation plays alone, as a machine of one state named after it.
    alone: bool,
    /// The machine as the scene has it.
    plain: Machine,
    /// The machine as it plays from the side faced: `Walk_up` instead of `Walk`.
    machine: Machine,
    /// The machine as it was at the end of the last whole step.
    run: MachinePlayer,
    /// Game time since the end of the last whole step, below [`TICK`].
    rest: f64,
    /// Game time at the end of the last whole step, from the start or the last jump.
    base: f64,
    /// The events told that the shown pose has played ahead of the last whole step, at their
    /// game time: the whole step plays them again and they are not told twice.
    told: Vec<(String, f64)>,
    /// The side of the scene's `directions` faced: down at first; none without `directions`.
    side: Option<usize>,
    /// The pose shown now: what the pointer is tested against.
    shown: Arc<Document>,
    /// Counts the changes of the pose shown: a frame that did not change is not drawn again.
    pose: u64,
    /// The script the scene was read from and the folder of its fonts: another theme of the
    /// scene is read from them.
    src: String,
    dir: Option<std::path::PathBuf>,
    /// The theme shown (`theme dark { … }`); empty is the scene as it is written.
    theme: String,
    /// The seed the game gave to what varies (`repeat … vary-rot 15`); 0 is the scene as written.
    vary_seed: u32,
}

/// One pose to draw, apart from the player: it can be drawn on another thread while the game
/// goes on.
#[derive(Clone, Debug)]
pub struct Frame {
    doc: Arc<Document>,
    flipped: bool,
}

impl Frame {
    /// The pose drawn at `scale` pixels a unit, premultiplied RGBA; a flipped side turned over.
    pub fn render(&self, scale: f64, background: bool) -> Option<Pixmap> {
        let mut px = motif_render::render_cpu(&self.doc, CpuOptions { scale, antialias: true, background })?;
        if self.flipped {
            let w = px.width() as usize * 4;
            for row in px.data_mut().chunks_exact_mut(w) {
                row.as_chunks_mut::<4>().0.reverse();
            }
        }
        Some(px)
    }

    /// The pose as triangles and small pictures for `scale` pixels a unit, in artboard units,
    /// not turned over: Godot turns a flipped side over when it draws them.
    #[cfg(feature = "mesh")]
    pub fn pieces(&self, cutter: &mut Cutter, scale: f64) -> Vec<Piece> {
        cutter.pieces(&self.doc, scale)
    }

    /// Appends the pose to a Vello scene: `transform` maps artboard units to the target's pixels,
    /// so a game draws all its characters into one scene and renders it in one pass. A flipped
    /// side is turned over inside the artboard. With `background`, the artboard's colour first.
    #[cfg(feature = "vello")]
    pub fn scene(&self, scene: &mut motif_render::vello::Scene, transform: motif_core::kurbo::Affine, background: bool) {
        let turn = if self.flipped {
            motif_core::kurbo::Affine::new([-1.0, 0.0, 0.0, 1.0, self.doc.artboard.width, 0.0])
        } else {
            motif_core::kurbo::Affine::IDENTITY
        };
        motif_render::draw_pose(scene, &self.doc, transform * turn, background);
    }

    pub fn flipped(&self) -> bool {
        self.flipped
    }

    /// Where every attachment point (`socket`) is in this pose, in the order of the scene.
    pub fn sockets(&self) -> Vec<Socket> {
        let doc = &self.doc;
        (0..doc.nodes.len())
            .filter(|&i| doc.nodes[i].socket)
            .map(|i| {
                let t = self.turn() * doc.world_transform(i);
                let [a, b, c, d, x, y] = t.as_coeffs();
                let scale_x = a.hypot(b);
                Socket {
                    name: doc.nodes[i].id.clone(),
                    x,
                    y,
                    rotation: b.atan2(a).to_degrees(),
                    scale_x,
                    scale_y: if scale_x > 1e-12 { (a * d - b * c) / scale_x } else { c.hypot(d) },
                    transform: t,
                }
            })
            .collect()
    }

    /// The attachment point named `name` in this pose.
    pub fn socket(&self, name: &str) -> Option<Socket> {
        self.sockets().into_iter().find(|s| s.name == name)
    }

    /// Every area (`area`) in this pose, in the order of the scene, hidden ones too.
    pub fn areas(&self) -> Vec<Area> {
        let doc = &self.doc;
        (0..doc.nodes.len())
            .filter(|&i| doc.nodes[i].area)
            .map(|i| {
                let n = &doc.nodes[i];
                let path = n.path().map(|p| self.turn() * doc.world_transform(i) * p).unwrap_or_default();
                let mut outline: Vec<Vec<Point>> = Vec::new();
                motif_core::kurbo::flatten(path.elements().iter().copied(), AREA_TOLERANCE, |el| match el {
                    PathEl::MoveTo(p) => outline.push(vec![p]),
                    PathEl::LineTo(p) => outline.last_mut().map_or((), |l| l.push(p)),
                    _ => {}
                });
                outline.retain(|l| l.len() > 2);
                let bounds = outline.iter().flatten().fold(None, |r: Option<Rect>, p| Some(r.map_or(Rect::from_points(*p, *p), |r| r.union_pt(*p))));
                Area { name: n.id.clone(), active: doc.is_visible(i) && doc.world_opacity(i) > 0.0, bounds: bounds.unwrap_or_default(), outline }
            })
            .collect()
    }

    /// The area named `name` in this pose.
    pub fn area(&self, name: &str) -> Option<Area> {
        self.areas().into_iter().find(|a| a.name == name)
    }

    /// Turns the artboard over for a flipped side, as it is drawn.
    fn turn(&self) -> Affine {
        if self.flipped { Affine::new([-1.0, 0.0, 0.0, 1.0, self.doc.artboard.width, 0.0]) } else { Affine::IDENTITY }
    }
}

/// How far an area's outline may stray from its curves, in artboard units.
const AREA_TOLERANCE: f64 = 0.25;

/// An attachment point in one pose, in artboard units (y down), on the side shown: a flipped
/// side has it turned over too.
#[derive(Clone, Debug, PartialEq)]
pub struct Socket {
    /// The object's name in the scene.
    pub name: String,
    pub x: f64,
    pub y: f64,
    /// Degrees, clockwise, of the object's x axis.
    pub rotation: f64,
    pub scale_x: f64,
    /// Negative when the point is mirrored (a flipped side, a negative scale).
    pub scale_y: f64,
    /// The whole placement: artboard units of the object to artboard units of the board.
    pub transform: Affine,
}

/// An area in one pose: its outline as closed polygons in artboard units (y down), on the side
/// shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    /// The shape's name in the scene.
    pub name: String,
    /// Shown in this pose: keyed `visible` or opacity can switch a hit zone on and off.
    pub active: bool,
    pub outline: Vec<Vec<Point>>,
    pub bounds: Rect,
}

/// What happened in one [`Player::advance`].
#[derive(Debug, Default, PartialEq)]
pub struct Step {
    /// Animation events passed, in order.
    pub events: Vec<Event>,
    /// The state entered, when the machine moved.
    pub state: Option<String>,
}

/// An animation event passed in one [`Player::advance`].
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub name: String,
    /// Seconds after the start of that `advance` it falls at, from 0 to its `dt`.
    pub time: f64,
    /// The event's data, in the order written: `event hit 0.3 damage=2` gives `damage` 2.
    pub data: Vec<(String, EventValue)>,
}

impl Event {
    /// The value of `key` in the event's data.
    pub fn get(&self, key: &str) -> Option<&EventValue> {
        self.data.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

impl Step {
    /// The names of the events, in order.
    pub fn names(&self) -> Vec<&str> {
        self.events.iter().map(|e| e.name.as_str()).collect()
    }
}

impl Player {
    /// Board `board` (a name or a number from 1; empty — the first) of scene `src`, played by
    /// machine `machine`, or by animation `animation` alone. With neither, the board's first
    /// machine, else its first animation, else the still board.
    pub fn load(src: &str, base: Option<&std::path::Path>, board: &str, machine: &str, animation: &str) -> Result<Player, String> {
        let boards = motif_script::parse_boards(src, base).map_err(|errs| errs.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))?;
        let names = || boards.iter().map(|s| format!("«{}»", s.doc.artboard.name)).collect::<Vec<_>>().join(", ");
        let at = match board.parse::<usize>() {
            _ if board.is_empty() => Some(0),
            Ok(n) if (1..=boards.len()).contains(&n) => Some(n - 1),
            _ => boards.iter().position(|s| s.doc.artboard.name == board),
        };
        let doc = at.and_then(|i| boards.get(i)).map(|s| s.doc.clone()).ok_or_else(|| format!("нет холста «{board}»; холсты: {}", names()))?;
        let board = at.unwrap_or(0);
        let alone = !animation.is_empty() || (machine.is_empty() && doc.machines.is_empty());
        let machine = if !animation.is_empty() {
            doc.animation(animation).ok_or_else(|| {
                let all: Vec<&str> = doc.animations.iter().map(|a| a.name.as_str()).collect();
                format!("нет анимации «{animation}»; анимации: {}", all.join(", "))
            })?;
            Self::alone(animation)
        } else if !machine.is_empty() {
            doc.machine(machine).cloned().ok_or_else(|| {
                let all: Vec<&str> = doc.machines.iter().map(|m| m.name.as_str()).collect();
                format!("нет машины «{machine}»; машины: {}", all.join(", "))
            })?
        } else if let Some(m) = doc.machines.first() {
            m.clone()
        } else {
            doc.animations.first().map_or_else(|| Machine { name: String::new(), ..Self::alone("") }, |a| Self::alone(&a.name))
        };
        let run = MachinePlayer::new(&machine);
        let side = doc.directions.as_ref().map(|_| 0);
        let plain = machine.clone();
        let shown = Arc::new(doc.clone());
        let (src, dir, theme) = (src.to_string(), base.map(std::path::Path::to_path_buf), String::new());
        let vary_seed = 0;
        let mut p = Player { doc, board, alone, plain, machine, run, rest: 0.0, base: 0.0, told: Vec::new(), side, shown, pose: 0, src, dir, theme, vary_seed };
        p.turn(side);
        Ok(p)
    }

    /// Plays on in scene `src`, the same scene changed and saved again while the game runs: the
    /// same board (by name, else by place) and machine (by name, else the only one), the state
    /// and its time, the inputs, springs, ropes, particles, the side and the seed go on, so a
    /// tweak shows at once without starting the scene again. A state, input or animation renamed
    /// in Motif is found by its hidden id. When the new scene has errors, or its board or
    /// machine is gone, the player plays on unchanged and the errors are returned. The theme
    /// shown stays; a theme the new scene no longer has gives way to the scene as written. The
    /// seed of what varies stays too.
    pub fn reload(&mut self, src: &str, base: Option<&std::path::Path>) -> Result<(), String> {
        let theme = self.theme.clone();
        self.read(src, base, &theme, self.vary_seed)?;
        self.src = src.to_string();
        self.dir = base.map(std::path::Path::to_path_buf);
        if !self.doc.themes.contains(&self.theme) {
            self.theme.clear();
        }
        Ok(())
    }

    /// The themes the board can be shown in, as the script names them (`theme dark { … }`).
    pub fn themes(&self) -> Vec<String> {
        self.doc.themes.clone()
    }

    /// The theme shown; empty for the scene as it is written.
    pub fn theme(&self) -> &str {
        &self.theme
    }

    /// Shows the scene in the theme `name`, or as it is written for an empty name. Only the
    /// look changes: the state and its time, the inputs, springs, ropes, particles, the side
    /// and the seed go on, and no time passes. Returns whether the look changed; a theme the
    /// board does not have is an error and changes nothing. The theme is the game's choice and
    /// is not a part of [`PlayerState`].
    pub fn set_theme(&mut self, name: &str) -> Result<bool, String> {
        if name == self.theme {
            return Ok(false);
        }
        if !name.is_empty() && !self.doc.themes.iter().any(|t| t == name) {
            let all =
                if self.doc.themes.is_empty() { "у холста нет тем".to_string() } else { format!("темы: {}", self.doc.themes.join(", ")) };
            return Err(format!("нет темы «{name}»; {all}"));
        }
        let (src, dir) = (self.src.clone(), self.dir.clone());
        self.read(&src, dir.as_deref(), name, self.vary_seed)?;
        self.theme = name.to_string();
        Ok(true)
    }

    /// The other files the scene is read with (`include "kit.msc"`), each once, as paths from
    /// the folder given to [`Player::load`]: the files those include are among them. A game
    /// that reloads a scene when its file changes watches these too and calls
    /// [`Player::reload`] when one of them changes. They are read from the disk whenever the
    /// script is read: at `load`, `reload`, `set_theme` and `set_vary_seed`.
    pub fn includes(&self) -> Vec<String> {
        self.doc.includes.clone()
    }

    /// The sides the board repeats along as a tile (`artboard … tile`): `(across, down)`. Its
    /// frame laid side by side along them shows no seam, since what reaches past an edge is
    /// drawn again from the opposite one.
    pub fn tile(&self) -> (bool, bool) {
        (self.doc.tile.x, self.doc.tile.y)
    }

    /// The words the game finds the board by (`tags трава земля` under its `artboard` line), as
    /// written. They do not change the drawing.
    pub fn tags(&self) -> &[String] {
        &self.doc.tags
    }

    /// Whether some repeats of the board differ from each other by a seed (`repeat … vary-rot
    /// 15`), so that [`set_vary_seed`](Self::set_vary_seed) gives another variant of the drawing.
    pub fn varies(&self) -> bool {
        self.doc.varies
    }

    /// The seed the game gave to what varies; 0 is the scene as it is written.
    pub fn vary_seed(&self) -> u32 {
        self.vary_seed
    }

    /// Shows another variant of the scene: the repeats that vary (`repeat … vary-at 5 4 vary-rot
    /// 15`) are counted from the seeds of the script with `seed` added to each. 0 is the scene
    /// as it is written, and the same number is the same drawing on every machine and in every
    /// run. Only the drawing changes: the state and its time, the inputs, springs, ropes,
    /// particles and the side go on, and no time passes. Returns whether the drawing changed (a
    /// scene where nothing varies stays as it is). Like the theme, this seed is the game's
    /// choice and is not a part of [`PlayerState`]; it has nothing to do with
    /// [`set_seed`](Self::set_seed), which seeds what is random while the scene plays.
    pub fn set_vary_seed(&mut self, seed: u32) -> Result<bool, String> {
        if seed == self.vary_seed {
            return Ok(false);
        }
        if !self.doc.varies {
            self.vary_seed = seed;
            return Ok(false);
        }
        let (src, dir, theme) = (self.src.clone(), self.dir.clone(), self.theme.clone());
        self.read(&src, dir.as_deref(), &theme, seed)?;
        self.vary_seed = seed;
        Ok(true)
    }

    /// Plays on in scene `src` shown in `theme`, with what varies counted from `vary_seed`. See
    /// [`reload`](Self::reload).
    fn read(&mut self, src: &str, base: Option<&std::path::Path>, theme: &str, vary_seed: u32) -> Result<(), String> {
        let reading = motif_script::Reading { theme: (!theme.is_empty()).then_some(theme), symbol_of: None, vary_seed };
        let boards = motif_script::parse_boards_as(src, base, reading).map_err(|errs| errs.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))?;
        let name = &self.doc.artboard.name;
        let doc = boards.iter().find(|s| s.doc.artboard.name == *name).or_else(|| boards.get(self.board)).map(|s| s.doc.clone());
        let doc = doc.ok_or_else(|| format!("в сцене больше нет холста «{name}»"))?;
        let plain = if self.alone {
            let old = self.plain.name.as_str();
            let id = self.doc.ids.get(IdKind::Animation, "", old);
            let anim = id.and_then(|id| doc.ids.name_of(IdKind::Animation, "", id)).filter(|a| doc.animation(a).is_some()).unwrap_or(old);
            match doc.animation(anim) {
                Some(_) => Self::alone(anim),
                None if old.is_empty() => Machine { name: String::new(), ..Self::alone("") },
                None => return Err(format!("в сцене больше нет анимации «{old}»")),
            }
        } else {
            let old = self.plain.name.as_str();
            let only = (self.doc.machines.len() == 1 && doc.machines.len() == 1).then(|| &doc.machines[0]);
            doc.machine(old).or(only).cloned().ok_or_else(|| format!("в сцене больше нет машины «{old}»"))?
        };
        self.run = self.run.carried(&self.plain, &self.doc, &plain, &doc);
        let side = self.side().to_string();
        let seed = self.doc.seed;
        self.doc = doc;
        self.doc.seed = seed;
        self.plain = plain;
        // The same side if the scene still has it, else down; none without `directions`.
        let side = self.doc.directions.as_ref().map(|d| d.find(&side).unwrap_or(0));
        self.side = None;
        self.turn(side);
        self.pose += 1;
        Ok(())
    }

    /// A machine of one state playing `anim`.
    fn alone(anim: &str) -> Machine {
        Machine {
            name: anim.to_string(),
            inputs: Vec::new(),
            listeners: Vec::new(),
            states: if anim.is_empty() { Vec::new() } else { vec![State::plays(anim, anim)] },
            transitions: Vec::new(),
            any_pos: None,
            layer: None,
        }
    }

    /// Seeds what is random in the scene (particles, poured fluid, rough lines) from the game:
    /// two copies of one character with other seeds differ, a replay with the same seed repeats.
    /// 0, as at the start, is the scene as Motif shows it.
    pub fn set_seed(&mut self, seed: u64) {
        self.doc.seed = seed;
        self.repose();
    }

    /// The artboard's colour.
    pub fn background(&self) -> motif_core::Color {
        self.doc.artboard.background
    }

    /// The artboard's width and height.
    pub fn size(&self) -> (f64, f64) {
        (self.doc.artboard.width, self.doc.artboard.height)
    }

    /// Passes the pointer (in artboard units, as the scene is shown) to the machine's `listen` lines.
    pub fn pointer(&mut self, at: Option<Point>, down: bool) {
        if !self.machine.listeners.is_empty() {
            // A flipped side is drawn turned over: the pointer is turned over to meet it.
            let at = at.map(|p| if self.flipped() { Point::new(self.doc.artboard.width - p.x, p.y) } else { p });
            self.run.pointer(&self.machine, &self.shown, at, down);
        }
    }

    /// The names of the scene's sides (down, down_right, right…); empty without `directions`.
    pub fn sides(&self) -> Vec<String> {
        self.doc.directions.as_ref().map_or_else(Vec::new, |d| d.names().iter().map(|n| n.to_string()).collect())
    }

    /// The side faced now, by name; empty without `directions`.
    pub fn side(&self) -> String {
        match (&self.doc.directions, self.side) {
            (Some(d), Some(k)) => d.names()[k].to_string(),
            _ => String::new(),
        }
    }

    /// Whether the side faced is drawn as another one turned over (a left side with `mirror`).
    pub fn flipped(&self) -> bool {
        matches!((&self.doc.directions, self.side), (Some(d), Some(k)) if d.shot(k).1)
    }

    /// Faces the side named `name`. Returns whether the side changed.
    pub fn set_side(&mut self, name: &str) -> Result<bool, String> {
        let d = self.doc.directions.as_ref().ok_or("в сцене нет строки directions")?;
        let k = d.find(name).ok_or_else(|| format!("нет стороны «{name}»; стороны: {}", d.names().join(", ")))?;
        Ok(self.turn(Some(k)))
    }

    /// Faces the side nearest to looking along `(x, y)`, `y` down. Returns whether the side changed.
    pub fn face_toward(&mut self, x: f64, y: f64) -> bool {
        let k = self.doc.directions.as_ref().and_then(|d| d.nearest(x, y));
        k.is_some() && self.turn(k)
    }

    /// Turns to side `k`. The state and its time stay: the walk goes on from the same step, and
    /// no event is sent, since time does not move.
    fn turn(&mut self, k: Option<usize>) -> bool {
        let changed = k != self.side;
        self.side = k;
        self.machine = match k {
            Some(k) => self.plain.facing(&self.doc, k),
            None => self.plain.clone(),
        };
        self.repose();
        // A mirrored side shows the same pose turned over: a new picture all the same.
        self.pose += changed as u64;
        changed
    }

    /// Poses the scene as it is now, seen from the side faced: the last whole step played on by
    /// the time since. Returns the events of that part, at their game time.
    fn repose(&mut self) -> Vec<(AnimEvent, f64)> {
        let (mut shown, passed) = if self.rest > 0.0 {
            let mut ahead = self.run.clone();
            let passed = ahead.pass(&self.machine, &self.doc, self.rest);
            if self.doc.has_sim() {
                let keys = ahead.keys(&self.machine, &self.doc);
                ahead.simulate(&self.doc, &keys, self.rest);
            }
            (ahead.pose(&self.machine, &self.doc), passed)
        } else {
            (self.run.pose(&self.machine, &self.doc), Vec::new())
        };
        if let (Some(d), Some(k)) = (&self.doc.directions, self.side) {
            shown.face(d.shot(k).0);
            shown.rig();
        }
        // A held pose, a paused or finished clip: the same picture, nothing to draw again.
        if !same_picture(&mut shown, &self.shown) {
            self.shown = Arc::new(shown);
            self.pose += 1;
        }
        passed.into_iter().map(|(e, t)| (e, self.base + t)).collect()
    }

    /// Changes whenever the pose shown changes.
    pub fn pose(&self) -> u64 {
        self.pose
    }

    /// The pose shown now, to draw.
    pub fn frame(&self) -> Frame {
        Frame { doc: self.shown.clone(), flipped: self.flipped() }
    }

    /// The animation playing now: the state's, from the side faced (`Walk_up`); in a blend
    /// state the one with the larger share.
    pub fn animation(&self) -> String {
        self.run.leading_anim(&self.machine, self.run.state).unwrap_or_default().to_string()
    }

    /// How far the state's animation has played, in seconds.
    pub fn time(&self) -> f64 {
        self.run.time + self.rest
    }

    /// Moves time on by `dt` seconds (0 or less changes nothing): every whole [`TICK`] reached
    /// takes the transitions due and steps the simulation. Returns every event passed, in order,
    /// with its time within `dt`, and the state entered.
    pub fn advance(&mut self, dt: f64) -> Step {
        if self.machine.states.is_empty() || dt.is_nan() || dt <= 0.0 {
            return Step::default();
        }
        let start = self.base + self.rest;
        let before = self.state();
        let mut passed = Vec::new();
        self.rest += dt;
        while self.rest >= TICK - 1e-9 {
            let at = self.base;
            passed.extend(self.run.pass(&self.machine, &self.doc, TICK).into_iter().map(|(e, t)| (e, at + t)));
            self.run.settle(&self.machine, &self.doc);
            if self.doc.has_sim() {
                let keys = self.run.keys(&self.machine, &self.doc);
                self.run.simulate(&self.doc, &keys, TICK);
            } else {
                self.run.sim = None;
            }
            self.base += TICK;
            self.rest = (self.rest - TICK).max(0.0);
        }
        let ahead = self.repose();
        let mut told = std::mem::replace(&mut self.told, ahead.iter().map(|(e, t)| (e.name.clone(), *t)).collect());
        passed.extend(ahead);
        let mut events = Vec::new();
        for (e, t) in passed {
            match told.iter().position(|(name, at)| *name == e.name && *at == t) {
                Some(k) => _ = told.swap_remove(k),
                None => events.push(Event { name: e.name, time: (t - start).clamp(0.0, dt), data: e.data }),
            }
        }
        let state = self.state();
        Step { events, state: (state != before).then_some(state) }
    }

    /// The state now, or the animation playing.
    pub fn state(&self) -> String {
        self.machine.states.get(self.run.state).map_or(String::new(), |s| s.name.clone())
    }

    pub fn inputs(&self) -> Vec<String> {
        self.machine.inputs.iter().map(|i| i.name.clone()).collect()
    }

    pub fn get(&self, input: &str) -> Option<f64> {
        self.machine.input(input).and_then(|i| self.run.values.get(i).copied())
    }

    pub fn set(&mut self, input: &str, value: f64) -> Result<(), String> {
        self.known(input)?;
        self.run.set(&self.machine, input, value);
        Ok(())
    }

    pub fn fire(&mut self, input: &str) -> Result<(), String> {
        self.known(input)?;
        self.run.fire(&self.machine, input);
        Ok(())
    }

    fn known(&self, input: &str) -> Result<(), String> {
        match self.machine.input(input) {
            Some(_) => Ok(()),
            None => Err(format!("у машины «{}» нет входа «{input}»; входы: {}", self.machine.name, self.inputs().join(", "))),
        }
    }

    /// Goes to `state` at once.
    pub fn jump(&mut self, state: &str) -> Result<(), String> {
        let k = self.machine.state(state).ok_or_else(|| {
            let all: Vec<&str> = self.machine.states.iter().map(|s| s.name.as_str()).collect();
            format!("у машины «{}» нет состояния «{state}»; состояния: {}", self.machine.name, all.join(", "))
        })?;
        self.run.jump(k);
        self.restep();
        Ok(())
    }

    pub fn restart(&mut self) {
        self.run = MachinePlayer::new(&self.machine);
        self.restep();
    }

    /// Steps start again from now, after a jump: the new state begins at once.
    fn restep(&mut self) {
        self.base += self.rest;
        self.rest = 0.0;
        self.told.clear();
        self.repose();
    }

    /// The attachment points of the pose shown now. See [`Frame::sockets`].
    pub fn sockets(&self) -> Vec<Socket> {
        self.frame().sockets()
    }

    /// The areas of the pose shown now. See [`Frame::areas`].
    pub fn areas(&self) -> Vec<Area> {
        self.frame().areas()
    }

    /// Everything that plays on from now, to save with the game. See [`PlayerState`].
    pub fn save_state(&self) -> PlayerState {
        PlayerState {
            format: STATE_FORMAT,
            machine: self.plain.name.clone(),
            states: self.plain.states.len(),
            inputs: self.plain.inputs.len(),
            run: self.run.clone(),
            rest: self.rest,
            base: self.base,
            told: self.told.clone(),
            side: self.side,
            seed: self.doc.seed,
        }
    }

    /// Plays on from a state saved by [`save_state`](Self::save_state) of the same scene and
    /// machine: the same `advance` calls after it give the same poses and events as they would
    /// have given then. A state of another machine is refused and the player stays as it was.
    pub fn load_state(&mut self, state: &PlayerState) -> Result<(), String> {
        let m = &self.plain;
        if state.format != STATE_FORMAT {
            return Err(format!("состояние сохранено в формате {}, а читается {STATE_FORMAT}", state.format));
        }
        if state.machine != m.name || state.states != m.states.len() || state.inputs != m.inputs.len() {
            return Err(format!(
                "состояние сохранено из машины «{}» ({} состояний, {} входов), а играет «{}» ({}, {})",
                state.machine,
                state.states,
                state.inputs,
                m.name,
                m.states.len(),
                m.inputs.len()
            ));
        }
        let run = &state.run;
        let side = match (state.side, self.doc.directions.as_ref()) {
            (None, None) => true,
            (Some(k), Some(d)) => k < d.names().len(),
            _ => false,
        };
        let fits = side
            && (run.state < m.states.len() || m.states.is_empty())
            && run.prev.is_none_or(|(k, _)| k < m.states.len())
            && run.values.len() == m.inputs.len()
            && [state.rest, state.base, run.time].iter().all(|t| t.is_finite());
        if !fits {
            return Err("сохранённое состояние не подходит к этой сцене".into());
        }
        self.run = state.run.clone();
        self.rest = state.rest;
        self.base = state.base;
        self.told = state.told.clone();
        self.doc.seed = state.seed;
        // Turning reposes from the loaded state; the game draws it again whatever it shows.
        self.turn(state.side);
        self.pose += 1;
        Ok(())
    }

    /// The pose now drawn at `scale` pixels a unit, premultiplied RGBA; a flipped side turned over.
    pub fn render(&self, scale: f64, background: bool) -> Option<Pixmap> {
        self.frame().render(scale, background)
    }
}

/// Whether `new` looks as `old` does. Time runs on in every pose, but only boiling lines are
/// drawn by it: they count as changed when their tick does.
fn same_picture(new: &mut Document, old: &Document) -> bool {
    let time = new.time;
    let boiled = new.nodes.iter().any(|n| n.brush.seed_at(&n.id, time) != n.brush.seed_at(&n.id, old.time));
    new.time = old.time;
    let same = !boiled && *new == *old;
    new.time = time;
    same
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: &str = r#"
artboard "Капля" 100x80
ellipse ball at 50 40 size 20 20 fill #5ee0a0
anim Idle 1s loop {
  ball.x 0: 50 | 1: 50
  event blink 0.5
}
anim Jump 0.5s {
  ball.y 0: 40 | 0.5: 10
}
machine Hero {
  input jump trigger
  input speed 0
  state Idle
  state Jump
  any -> Jump when jump
  Jump -> Idle at end
}
"#;

    #[test]
    fn a_machine_plays_and_reports_states_and_events() {
        let mut p = Player::load(SCENE, None, "", "", "").unwrap();
        assert_eq!((p.size(), p.state()), ((100.0, 80.0), "Idle".to_string()));
        assert_eq!(p.inputs(), ["jump", "speed"]);
        let step = p.advance(0.6);
        assert_eq!((step.names(), step.state.as_deref()), (vec!["blink"], None));
        assert!((step.events[0].time - 0.5).abs() < 1e-9, "{:?}", step.events);
        p.fire("jump").unwrap();
        // A trigger is seen at the end of the step under way.
        assert_eq!(p.advance(TICK).state.as_deref(), Some("Jump"));
        for _ in 0..60 {
            p.advance(0.01);
        }
        assert_eq!(p.state(), "Idle", "back at the end of Jump");
        p.set("speed", 2.0).unwrap();
        assert_eq!(p.get("speed"), Some(2.0));
        assert!(p.set("fly", 1.0).unwrap_err().contains("jump, speed"));
        p.jump("Jump").unwrap();
        assert_eq!(p.state(), "Jump");
        p.restart();
        assert_eq!((p.state(), p.get("speed")), ("Idle".to_string(), Some(0.0)));
        let px = p.render(2.0, false).unwrap();
        assert_eq!((px.width(), px.height()), (200, 160));
    }

    /// Plays `godot-addon/test/sides.txt` and writes the log line of each step, the same way
    /// `godot-addon/test/test.gd` does through the `MotifSprite` node.
    fn sides_log(script: &str) -> String {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/directions.msc")).unwrap();
        let mut p = Player::load(&src, None, "", "Walker", "").unwrap();
        let mut log = String::new();
        for line in script.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let words: Vec<&str> = line.split_whitespace().collect();
            let num = |i: usize| words[i].parse::<f64>().unwrap();
            let events = match words[0] {
                "advance" => p.advance(num(1)).events.into_iter().map(|e| e.name).collect(),
                "side" => {
                    p.set_side(words[1]).unwrap();
                    Vec::new()
                }
                "facing" => {
                    p.face_toward(num(1), num(2));
                    Vec::new()
                }
                "set" => {
                    p.set(words[1], num(2)).unwrap();
                    Vec::new()
                }
                other => panic!("нет шага {other}"),
            };
            let flip = if p.flipped() { " flipped" } else { "" };
            log += &format!("{line} | {} {} {}{flip} t={:.3} events=[{}]\n", p.state(), p.animation(), p.side(), p.time(), events.join(", "));
        }
        log
    }

    #[test]
    fn turning_keeps_the_step_and_sends_no_events() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../godot-addon/test/");
        let log = sides_log(&std::fs::read_to_string(format!("{dir}sides.txt")).unwrap());
        if std::env::var_os("MOTIF_BLESS").is_some() {
            std::fs::write(format!("{dir}sides.expected"), &log).unwrap();
        }
        assert_eq!(log, std::fs::read_to_string(format!("{dir}sides.expected")).unwrap());
        // The rules the log shows, said out loud.
        for line in log.lines().filter(|l| !l.starts_with("advance")) {
            assert!(line.ends_with("events=[]"), "a turn sends nothing: {line}");
        }
        let at = |step: &str| log.lines().position(|l| l.starts_with(step)).unwrap();
        let lines: Vec<&str> = log.lines().collect();
        let time = |l: &str| l.split(" t=").nth(1).unwrap().split(' ').next().unwrap().to_string();
        let up = at("side up");
        assert_eq!(time(lines[up]), time(lines[up - 1]), "the walk goes on from the same step");
        assert!(lines[up].contains("Walk Walk_up up"), "{}", lines[up]);
        assert!(lines[at("facing -1 0")].contains("Walk Walk left flipped"), "{log}");
    }

    #[test]
    fn a_flipped_side_is_drawn_and_pointed_at_turned_over() {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/directions.msc")).unwrap();
        let mut p = Player::load(&src, None, "", "", "").unwrap();
        assert_eq!((p.side(), p.sides().len()), ("down".to_string(), 8));
        p.set_side("right").unwrap();
        let right = p.render(0.5, false).unwrap();
        assert!(p.set_side("left").unwrap() && p.flipped());
        assert!(!p.set_side("left").unwrap(), "the same side again is no turn");
        let left = p.render(0.5, false).unwrap();
        let w = right.width() as usize;
        for y in (0..right.height() as usize).step_by(7) {
            for x in (0..w).step_by(5) {
                assert_eq!(right.pixels()[y * w + x], left.pixels()[y * w + (w - 1 - x)], "{x},{y}");
            }
        }
        assert!(p.set_side("sideways").unwrap_err().contains("down, down_right"));
        assert!(!p.face_toward(0.0, 0.0), "no look, no turn");
        let mut plain = Player::load(SCENE, None, "", "", "").unwrap();
        assert!(plain.set_side("up").is_err() && plain.side().is_empty() && plain.sides().is_empty());
    }

    #[test]
    fn an_animation_plays_alone_and_mistakes_are_named() {
        let mut p = Player::load(SCENE, None, "1", "", "Jump").unwrap();
        assert_eq!(p.state(), "Jump");
        p.advance(0.5);
        assert!(p.inputs().is_empty());
        assert!(Player::load(SCENE, None, "Меню", "", "").unwrap_err().contains("«Капля»"));
        assert!(Player::load(SCENE, None, "", "Boss", "").unwrap_err().contains("Hero"));
        assert!(Player::load(SCENE, None, "", "", "Run").unwrap_err().contains("Idle, Jump"));
        assert!(Player::load("rect", None, "", "", "").is_err());
    }

    #[test]
    fn a_still_pose_is_not_drawn_again_and_a_turn_always_is() {
        let mut p = Player::load(SCENE, None, "", "", "").unwrap();
        let first = p.pose();
        // Idle keeps the ball where it is: the same picture, frame after frame.
        p.advance(0.1);
        p.advance(0.1);
        assert_eq!(p.pose(), first);
        p.fire("jump").unwrap();
        // The jump starts from where the ball is and lifts it on the next step.
        p.advance(0.1);
        p.advance(0.1);
        assert_eq!(p.state(), "Jump");
        assert_ne!(p.pose(), first);
        let walker = std::fs::read_to_string("../../examples/directions.msc").unwrap();
        let mut w = Player::load(&walker, None, "", "", "").unwrap();
        w.set_side("right").unwrap();
        let right = w.pose();
        // The left side is the right one turned over: the same pose, another picture.
        w.set_side("left").unwrap();
        assert!(w.flipped() && w.pose() != right);
        // Boiling lines redraw with time though nothing moves.
        let boil = "artboard \"Кипение\" 100x80\nrect r at 50 40 size 40 30 fill #5ee0a0 rough 3 40 boil 8\nanim Idle 1s loop {\n  r.x 0: 50 | 1: 50\n}\n";
        let mut b = Player::load(boil, None, "", "", "").unwrap();
        b.advance(0.01);
        let before = b.pose();
        b.advance(0.2);
        assert_ne!(b.pose(), before);
    }

    /// A badge whose hole is cut live: still in Idle, the cutter slides in Slide.
    const CUT: &str = r#"motif 3
artboard "Вырез" 100x80
group badge at 50 40 combine subtract {
  rect plate size 60 40 fill #5ee0a0 stroke #1b1d24 2
  ellipse hole at 0 0 size 20 20 fill #ff5a36
}
anim Idle 1s loop {
  badge.x 0: 50 | 1: 50
}
anim Slide 1s {
  hole.x 0: 0 | 1: 16
}
machine M {
  input go trigger
  input over false
  state Idle
  state Slide
  any -> Slide when go
  listen badge hover -> over
}
"#;

    #[test]
    fn a_live_operation_plays_in_the_game_as_it_is_drawn() {
        let mut p = Player::load(CUT, None, "", "", "").unwrap();
        let outline = |p: &Player| {
            let doc = p.frame().doc;
            let plate = doc.nodes.iter().find(|n| n.id == "plate").unwrap();
            let hole = doc.nodes.iter().find(|n| n.id == "hole").unwrap();
            assert!(hole.absorbed && !plate.absorbed, "the cutter is not painted, the plate bears the result");
            plate.path().unwrap().to_svg()
        };
        // Nothing moves in Idle: the result is worked out once and the picture is not drawn again.
        let (first, still) = (p.pose(), outline(&p));
        let counted = motif_core::combine_misses();
        for _ in 0..30 {
            p.advance(1.0 / 60.0);
        }
        assert_eq!((p.pose(), outline(&p)), (first, still.clone()));
        assert_eq!(motif_core::combine_misses(), counted, "still sources are not combined again");
        // The pointer passes through the hole and lands on what is left of the plate.
        for (at, over) in [((50.0, 40.0), 0.0), ((25.0, 40.0), 1.0), ((95.0, 40.0), 0.0)] {
            p.pointer(Some(Point::new(at.0, at.1)), false);
            p.advance(TICK);
            assert_eq!(p.get("over"), Some(over), "at {at:?}");
        }
        // The frame the game draws has the hole cut through: nothing is painted there, not even
        // the cutter's own colour.
        let px = p.render(1.0, false).unwrap();
        let at = |x: usize, y: usize| px.pixels()[y * px.width() as usize + x];
        assert_eq!((at(50, 40).alpha(), at(30, 40).alpha()), (0, 255));
        // The cutter slides: the outline follows it, and the same time gives the same outline
        // however it is cut into frames.
        p.fire("go").unwrap();
        let mut q = Player::load(CUT, None, "", "", "").unwrap();
        q.fire("go").unwrap();
        for _ in 0..30 {
            p.advance(1.0 / 60.0);
        }
        for _ in 0..72 {
            q.advance(1.0 / 144.0);
        }
        assert_eq!(p.state(), "Slide");
        assert_ne!(p.pose(), first);
        assert_ne!(outline(&p), still);
        assert_eq!(outline(&p), outline(&q));
        // A saved game comes back to the same picture.
        let saved = p.save_state();
        let mut r = Player::load(CUT, None, "", "", "").unwrap();
        r.load_state(&saved).unwrap();
        assert_eq!(outline(&r), outline(&p));
    }

    /// A spring scene whose machine sends events and switches states: what a game hears and
    /// shows after the same time must not depend on how it was cut into frames.
    const SPRUNG: &str = r#"
artboard "Пружина" 100x80
ellipse ball at 50 40 size 20 20 fill #5ee0a0 spring 3 0.2
ellipse sparks at 50 40 size 4 4 fill #ffd23f emit 30 life 0.5 speed 60 spread 90
anim Idle 0.4s loop {
  ball.x 0: 30 | 0.2: 70 | 0.4: 30
  event step 0 0.2
}
anim Hit 0.3s {
  ball.y 0: 40 | 0.15: 20 | 0.3: 40
  event hit 0.1
}
machine M {
  input hurt trigger
  state Idle
  state Hit
  any -> Hit when hurt
  Hit -> Idle at end
}
"#;

    /// Plays `seconds` in frames of `dt`, firing `hurt` once at 0.5 s. Returns the events with
    /// their game time, the state and the ball's place at the end.
    fn play(dt: f64, seconds: f64) -> (Vec<(String, f64)>, String, f64, f64) {
        let mut p = Player::load(SPRUNG, None, "", "", "").unwrap();
        let (mut now, mut events, mut hurt) = (0.0, Vec::new(), false);
        while now < seconds - 1e-9 {
            if !hurt && now >= 0.5 - 1e-9 {
                p.fire("hurt").unwrap();
                hurt = true;
            }
            let step = p.advance(dt);
            events.extend(step.events.into_iter().map(|e| (e.name, now + e.time)));
            now += dt;
        }
        let ball = p.frame().doc.nodes.iter().find(|n| n.id == "ball").map(|n| (n.x, n.y)).unwrap();
        (events, p.state(), ball.0, ball.1)
    }

    #[test]
    fn the_same_time_plays_the_same_at_any_frame_rate() {
        let (e60, s60, x60, y60) = play(1.0 / 60.0, 2.0);
        let (e144, s144, x144, y144) = play(1.0 / 144.0, 2.0);
        let (e30, s30, x30, y30) = play(1.0 / 30.0, 2.0);
        let names = |e: &[(String, f64)]| e.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
        assert_eq!(names(&e60), names(&e144));
        assert_eq!(names(&e60), names(&e30));
        assert!(names(&e60).contains(&"hit".to_string()), "{e60:?}");
        for (a, b) in e60.iter().zip(&e144) {
            assert!((a.1 - b.1).abs() < 1e-6, "{} at {} and {}", a.0, a.1, b.1);
        }
        assert_eq!((s60.as_str(), s144.as_str(), s30.as_str()), ("Idle", "Idle", "Idle"));
        // The spring is stepped by whole ticks, the same at every rate.
        assert!((x60 - x144).abs() < 1e-6 && (y60 - y144).abs() < 1e-6, "{x60},{y60} / {x144},{y144}");
        assert!((x60 - x30).abs() < 1e-6 && (y60 - y30).abs() < 1e-6, "{x60},{y60} / {x30},{y30}");
    }

    #[test]
    fn the_same_steps_give_the_same_state_and_events_come_in_order() {
        let steps = [0.013, 0.021, 0.0, 0.004, 0.05, 0.017, 0.033, 0.002, 0.1, 0.016];
        let run = || {
            let mut p = Player::load(SPRUNG, None, "", "", "").unwrap();
            let mut log = Vec::new();
            for (k, dt) in steps.iter().cycle().take(80).enumerate() {
                if k == 30 {
                    p.fire("hurt").unwrap();
                }
                let step = p.advance(*dt);
                assert!(step.events.windows(2).all(|w| w[0].time <= w[1].time), "{:?}", step.events);
                assert!(step.events.iter().all(|e| (0.0..=*dt).contains(&e.time)), "{:?} in {dt}", step.events);
                log.push((step, p.time(), p.frame().doc.clone()));
            }
            log
        };
        assert!(run() == run(), "two runs of one dt sequence differ");
        // A long frame passes several events of a looping animation at once, all of them.
        let mut p = Player::load(SPRUNG, None, "", "", "").unwrap();
        let step = p.advance(1.0);
        assert_eq!(step.names(), ["step"; 6]);
        let times: Vec<f64> = step.events.iter().map(|e| (e.time * 1000.0).round() / 1000.0).collect();
        assert_eq!(times, [0.0, 0.2, 0.4, 0.6, 0.8, 1.0]);
    }

    #[test]
    fn advance_zero_changes_nothing() {
        let mut p = Player::load(SPRUNG, None, "", "", "").unwrap();
        p.advance(0.37);
        p.fire("hurt").unwrap();
        let (pose, time, frame) = (p.pose(), p.time(), p.frame().doc.clone());
        for dt in [0.0, -1.0, f64::NAN] {
            assert_eq!(p.advance(dt), Step::default());
        }
        assert_eq!((p.pose(), p.time(), p.state()), (pose, time, "Idle".to_string()));
        assert!(*p.frame().doc == *frame);
        // The trigger is still waiting for real time to pass.
        assert_eq!(p.advance(TICK).state.as_deref(), Some("Hit"));
    }

    #[test]
    fn the_games_seed_changes_what_is_random_and_repeats() {
        let sparks = |seed: u64| {
            let mut p = Player::load(SPRUNG, None, "", "", "").unwrap();
            p.set_seed(seed);
            p.advance(0.5);
            p.frame().doc.clone()
        };
        assert!(sparks(7) == sparks(7));
        assert!(sparks(7) != sparks(8));
        assert!(
            sparks(0) == {
                let mut p = Player::load(SPRUNG, None, "", "", "").unwrap();
                p.advance(0.5);
                p.frame().doc.clone()
            }
        );
    }

    /// An arm that swings a gun: a muzzle to attach a flash to, and a hit zone shown for a
    /// moment of the swing.
    const ARMED: &str = r#"
artboard "Рука" 200x200
bone arm at 100 100 len 60 {
  group muzzle at 60 0 socket
}
rect hitbox at 100 40 size 40 20 fill #ff0000 area
anim Swing 1s {
  arm.rot 0: 0 | 1: 90
  hitbox.visible 0: 0 | 0.5: 1
}
"#;

    #[test]
    fn sockets_follow_the_bones_and_areas_are_read_but_not_drawn() {
        let mut p = Player::load(ARMED, None, "", "", "Swing").unwrap();
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        let m = p.frame().socket("muzzle").unwrap();
        assert!(near(m.x, 160.0) && near(m.y, 100.0) && near(m.rotation, 0.0) && near(m.scale_x, 1.0) && near(m.scale_y, 1.0), "{m:?}");
        assert_eq!(p.areas().iter().map(|a| (a.name.as_str(), a.active)).collect::<Vec<_>>(), [("hitbox", false)]);
        p.advance(1.0);
        // The bone has turned a quarter clockwise (y down): the muzzle is below the shoulder.
        let m = p.frame().socket("muzzle").unwrap();
        assert!(near(m.x, 100.0) && near(m.y, 160.0) && near(m.rotation, 90.0), "{m:?}");
        let hit = p.frame().area("hitbox").unwrap();
        assert!(hit.active);
        assert_eq!(hit.outline.len(), 1);
        let b = hit.bounds;
        assert!(near(b.x0, 80.0) && near(b.y0, 30.0) && near(b.x1, 120.0) && near(b.y1, 50.0), "{b:?}");
        // Never painted: the red rectangle is not in the picture.
        let px = p.render(1.0, false).unwrap();
        assert_eq!(px.pixel(100, 40).unwrap().alpha(), 0);

        // A flipped side turns both over, as it turns the picture over.
        let turned = Frame { doc: p.frame().doc, flipped: true };
        let m = turned.socket("muzzle").unwrap();
        assert!(near(m.x, 100.0) && near(m.y, 160.0) && near(m.rotation, 90.0) && m.scale_y < 0.0, "{m:?}");
        let b = turned.area("hitbox").unwrap().bounds;
        assert!(near(b.x0, 80.0) && near(b.x1, 120.0), "{b:?}");
        let mut q = Player::load(&ARMED.replace("at 60 0", "at 60 10"), None, "", "", "Swing").unwrap();
        q.advance(1.0);
        let (a, b) = (q.frame().socket("muzzle").unwrap(), Frame { doc: q.frame().doc, flipped: true }.socket("muzzle").unwrap());
        assert!(near(a.x, 90.0) && near(b.x, 110.0) && near(a.y, b.y), "{a:?} / {b:?}");
    }

    #[test]
    fn events_come_with_their_data() {
        let src = SPRUNG.replace("event hit 0.1", "event hit 0.1 damage=2 crit=true from=\"спина\"");
        // Whole frames and frames that show part of a step ahead: the data comes either way.
        for dt in [0.25, 0.004] {
            let mut p = Player::load(&src, None, "", "", "").unwrap();
            p.fire("hurt").unwrap();
            let mut hits = Vec::new();
            for _ in 0..(0.3 / dt) as usize {
                hits.extend(p.advance(dt).events.into_iter().filter(|e| e.name == "hit"));
            }
            assert_eq!(hits.len(), 1, "{hits:?}");
            assert_eq!(hits[0].get("damage"), Some(&EventValue::Number(2.0)));
            assert_eq!(hits[0].get("crit"), Some(&EventValue::Bool(true)));
            assert_eq!(hits[0].get("from"), Some(&EventValue::Text("спина".into())));
            assert_eq!(hits[0].get("nothing"), None);
        }
        let mut p = Player::load(&src, None, "", "", "").unwrap();
        assert!(p.advance(0.1).events.iter().all(|e| e.data.is_empty()), "an event without data has none");
    }

    #[test]
    fn a_saved_state_plays_on_the_same_in_a_new_player() {
        let steps = [0.013, 0.021, 0.004, 0.05, 0.017, 0.033, 0.002, 0.016];
        let on = |p: &mut Player| {
            let mut log = Vec::new();
            for (k, dt) in steps.iter().cycle().take(60).enumerate() {
                if k == 25 {
                    p.set("hurt", 1.0).unwrap();
                }
                let step = p.advance(*dt);
                log.push((step, p.state(), p.time(), p.frame().doc.clone()));
            }
            log
        };
        let mut p = Player::load(SPRUNG, None, "", "", "").unwrap();
        p.set_seed(42);
        // Saved mid-step, mid-spring, with sparks in the air, a trigger waiting and an event
        // already told from the part of a step shown ahead.
        p.advance(0.47);
        while p.told.is_empty() {
            p.advance(0.004);
            assert!(p.time() < 2.0, "no event was shown ahead of a step");
        }
        p.fire("hurt").unwrap();
        assert!(p.run.sim.is_some() && p.rest > 0.0);
        let bytes = p.save_state().to_bytes();
        let ahead = on(&mut p);
        assert!(ahead.iter().any(|(s, ..)| s.names().contains(&"hit")), "the trigger fires after the load too");

        let mut q = Player::load(SPRUNG, None, "", "", "").unwrap();
        let pose = q.pose();
        q.load_state(&PlayerState::from_bytes(&bytes).unwrap()).unwrap();
        assert_ne!(q.pose(), pose, "the loaded pose is drawn");
        assert!(on(&mut q) == ahead, "a loaded game plays on otherwise than the saved one");
    }

    #[test]
    fn a_saved_side_comes_back_and_a_foreign_state_is_refused() {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/directions.msc")).unwrap();
        let mut p = Player::load(&src, None, "", "Walker", "").unwrap();
        p.set("speed", 1.0).unwrap();
        p.advance(0.3);
        p.face_toward(-1.0, 0.0);
        let state = p.save_state();
        let mut q = Player::load(&src, None, "", "Walker", "").unwrap();
        q.load_state(&state).unwrap();
        assert_eq!((q.side(), q.flipped(), q.animation(), q.time()), (p.side(), true, p.animation(), p.time()));
        assert!(*q.frame().doc == *p.frame().doc);

        let mut other = Player::load(SPRUNG, None, "", "", "").unwrap();
        let before = other.save_state();
        let err = other.load_state(&state).unwrap_err();
        assert!(err.contains("«Walker»") && err.contains("«M»"), "{err}");
        assert!(other.save_state() == before, "a refused state changes nothing");
        assert!(PlayerState::from_bytes(b"{").unwrap_err().contains("не читается"));
        let mut json: serde_json::Value = serde_json::from_slice(&state.to_bytes()).unwrap();
        json["format"] = 99.into();
        let err = q.load_state(&serde_json::from_value(json).unwrap()).unwrap_err();
        assert!(err.contains("формате 99"), "{err}");
    }

    /// The spring scene with hidden ids, as Motif saves it.
    const RELOADED: &str = r#"
artboard "Пружина" 100x80
ellipse ball at 50 40 size 20 20 fill #5ee0a0 spring 3 0.2
ellipse sparks at 50 40 size 4 4 fill #ffd23f emit 30 life 0.5 speed 60 spread 90
anim Idle 0.4s loop id=a001 {
  ball.x 0: 30 | 0.2: 70 | 0.4: 30
  event step 0 0.2 id=e001
}
anim Hit 0.6s id=a002 {
  ball.y 0: 40 | 0.3: 20 | 0.6: 40
  event hit 0.1 id=e002
}
machine M {
  input hurt trigger id=i001
  input power 0 id=i002
  state Idle id=s001
  state Hit id=s002
  any -> Hit when hurt
  Hit -> Idle at end
}
"#;

    fn ball(p: &Player) -> (f64, f64) {
        p.frame().doc.nodes.iter().find(|n| n.id == "ball").map(|n| (n.x, n.y)).unwrap()
    }

    #[test]
    fn a_reload_plays_on_from_the_same_state_with_the_change() {
        let mut p = Player::load(RELOADED, None, "", "", "").unwrap();
        p.set_seed(5);
        p.set("power", 0.7).unwrap();
        p.advance(0.5);
        p.fire("hurt").unwrap();
        // Whole steps: the pose shown is the spring's own, nothing played ahead with the old one.
        p.advance(0.2);
        let (time, at) = (p.time(), ball(&p));
        assert_eq!(p.state(), "Hit");
        // Everything but the ball, the sparks in the air among it.
        let rest = |p: &Player| p.frame().doc.nodes.iter().filter(|n| n.id != "ball").cloned().collect::<Vec<_>>();
        let flying = rest(&p);
        assert!(flying.iter().any(|n| n.particles.as_ref().is_some_and(|p| !p.is_empty())), "no sparks in the air");
        // Renamed in Motif (the ids stay), stiffer, recoloured.
        let changed = RELOADED
            .replace("state Hit id", "state Struck anim Hit id")
            .replace("-> Hit", "-> Struck")
            .replace("Hit ->", "Struck ->")
            .replace("spring 3 0.2", "spring 6 0.2")
            .replace("#5ee0a0", "#ff0000");
        let pose = p.pose();
        p.reload(&changed, None).unwrap();
        assert_eq!((p.state().as_str(), p.time(), p.get("power")), ("Struck", time, Some(0.7)));
        assert_ne!(p.pose(), pose, "the change is drawn");
        let b = p.frame().doc.nodes.iter().find(|n| n.id == "ball").unwrap().clone();
        assert_eq!(b.fill.map(|c| (c.r, c.g, c.b)), Some((255, 0, 0)));
        // The spring goes on from where it was, behind its keys, and is not set back to rest.
        assert_eq!((b.x, b.y), at);
        let keyed = p.run.keys(&p.machine, &p.doc).nodes.iter().find(|n| n.id == "ball").map(|n| (n.x, n.y)).unwrap();
        assert!((keyed.0 - at.0).abs() + (keyed.1 - at.1).abs() > 0.5, "the spring was at rest: {keyed:?} / {at:?}");
        assert!(rest(&p) == flying, "the sparks in the air stay");
        assert_eq!(p.doc.seed, 5);
        // And plays on: the clip ends, the machine goes back to Idle.
        let mut back = None;
        for _ in 0..40 {
            back = back.or(p.advance(1.0 / 60.0).state);
        }
        assert_eq!(back.as_deref(), Some("Idle"));
    }

    #[test]
    fn a_broken_or_foreign_reload_changes_nothing_and_a_lost_state_starts_again() {
        let mut p = Player::load(RELOADED, None, "", "", "").unwrap();
        p.fire("hurt").unwrap();
        p.advance(0.2);
        let (state, time, frame) = (p.state(), p.time(), p.frame().doc.clone());
        let broken = RELOADED.replace("ellipse ball", "ellipse ball ball");
        assert!(p.reload(&broken, None).is_err());
        let err = p
            .reload(&RELOADED.replace("machine M", "machine N").replace("artboard", "anim Extra 1s {\n}\nmachine O {\n  state Extra\n}\nartboard"), None)
            .unwrap_err();
        assert!(err.contains("«M»"), "{err}");
        assert_eq!((p.state(), p.time()), (state, time));
        assert!(*p.frame().doc == *frame);
        // A machine renamed, when it is the only one, is still the machine.
        p.reload(&RELOADED.replace("machine M", "machine Hero"), None).unwrap();
        assert_eq!((p.state(), p.time()), ("Hit".to_string(), time));
        // The state played is gone (no id, no name): the machine starts again.
        let gone = RELOADED.replace("  state Hit id=s002\n", "").replace("  any -> Hit when hurt\n  Hit -> Idle at end\n", "");
        p.reload(&gone, None).unwrap();
        assert_eq!(p.state(), "Idle");
        assert!(p.time() < TICK, "{}", p.time());
    }

    #[test]
    fn a_scene_plays_with_the_files_it_includes_and_follows_them_on_reload() {
        let dir = std::env::temp_dir().join(format!("motif-runtime-include-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("kits")).unwrap();
        let kit = |face: &str| {
            format!("include \"colors.msc\"\ntheme night {{\n  ink = #ffffff\n}}\nsymbol Dot {{\n  ellipse d size 6 6 fill {face} stroke ink 1\n}}\n")
        };
        std::fs::write(dir.join("kits/colors.msc"), "let ink = #000000\n").unwrap();
        std::fs::write(dir.join("kits/kit.msc"), kit("#ff0000")).unwrap();
        let src = format!("include \"kits/kit.msc\"\n{RELOADED}use Dot dot at 10 10\n");
        // A scene that is not read from a folder has nowhere to find the file.
        assert!(Player::load(&src, None, "", "", "").unwrap_err().contains("нет папки"));
        let mut p = Player::load(&src, Some(&dir), "", "", "").unwrap();
        // The files a game watches besides the scene, as paths from the folder of the scene.
        assert_eq!(p.includes(), ["kits/kit.msc", "kits/colors.msc"]);
        let dot = |p: &Player| p.frame().doc.node("dot-d").map(|n| (n.fill.unwrap().to_hex(), n.stroke.unwrap().to_hex())).unwrap();
        assert_eq!(dot(&p), ("#ff0000".to_string(), "#000000".to_string()));
        // The theme of the kit is a theme of the scene.
        assert_eq!(p.themes(), ["night"]);
        assert_eq!(p.set_theme("night"), Ok(true));
        assert_eq!(dot(&p).1, "#ffffff");
        // The kit changed: the same script read again shows it, and what plays goes on.
        p.fire("hurt").unwrap();
        p.advance(0.1);
        let (state, time) = (p.state(), p.time());
        std::fs::write(dir.join("kits/kit.msc"), kit("#00ff00")).unwrap();
        p.reload(&src, Some(&dir)).unwrap();
        assert_eq!(dot(&p), ("#00ff00".to_string(), "#ffffff".to_string()));
        assert_eq!((p.state(), p.time(), p.theme()), (state, time, "night"));
        // A kit with a mistake: the reload is refused and the scene plays on as it was.
        std::fs::write(dir.join("kits/kit.msc"), "symbol Dot {\n").unwrap();
        assert!(p.reload(&src, Some(&dir)).unwrap_err().contains("в подключённом файле «kits/kit.msc» ошибка"));
        assert_eq!(dot(&p).0, "#00ff00");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_games_seed_of_what_varies_gives_another_drawing_and_nothing_that_plays_changes() {
        let src = format!(
            "{RELOADED}group stones at 20 60 repeat grid 4 1 step 20 0 vary-at 4 3 vary-rot 30 vary-seed 2 {{\n  rect stone size 8 6 fill #808080\n}}\n"
        );
        let stones =
            |p: &Player| p.frame().doc.nodes.iter().filter(|n| n.id.starts_with("stones-")).map(|n| (n.id.clone(), n.x, n.y, n.rotation)).collect::<Vec<_>>();
        let play = |seed: Option<u32>| {
            let mut p = Player::load(&src, None, "", "", "").unwrap();
            p.set_seed(5);
            p.fire("hurt").unwrap();
            let mut events = Vec::new();
            for step in 0..30 {
                // The variant is changed in the middle of a clip, with sparks in the air.
                if let Some(seed) = seed.filter(|_| step == 12) {
                    let (pose, state, time, at) = (p.pose(), p.state(), p.time(), ball(&p));
                    assert_eq!(p.set_vary_seed(seed), Ok(true));
                    assert_eq!((p.state(), p.time(), ball(&p), p.vary_seed()), (state, time, at, seed));
                    assert_ne!(p.pose(), pose, "the new drawing is shown");
                    assert_eq!(p.set_vary_seed(seed), Ok(false));
                }
                events.extend(p.advance(1.0 / 60.0).events.into_iter().map(|e| e.name));
            }
            (p, events)
        };
        let (plain, plain_events) = play(None);
        let (mut other, other_events) = play(Some(7));
        assert!(plain.varies() && plain.vary_seed() == 0);
        // The same states, events and sparks; the stones lie another way.
        assert_eq!((other.state(), other.time(), other_events), (plain.state(), plain.time(), plain_events));
        let rest = |p: &Player| {
            p.frame().doc.nodes.iter().filter(|n| !n.id.starts_with("stones-")).map(|n| (n.id.clone(), n.x, n.y, n.particles.clone())).collect::<Vec<_>>()
        };
        assert!(rest(&other) == rest(&plain));
        assert_ne!(stones(&other), stones(&plain));
        // The same seed in another player is the same drawing; seed 0 is the scene as written.
        let (again, _) = play(Some(7));
        assert_eq!(stones(&again), stones(&other));
        assert_eq!(other.set_vary_seed(0), Ok(true));
        assert!(*other.frame().doc == *plain.frame().doc);
        // A reload keeps the seed of the game: the scene as if every `vary-seed` were 7 larger.
        other.set_vary_seed(7).unwrap();
        let seven = stones(&other);
        other.reload(&src.replace("fill #808080", "fill #909090"), None).unwrap();
        assert_eq!((other.vary_seed(), stones(&other)), (7, seven.clone()));
        let mut written = Player::load(&src.replace("vary-seed 2", "vary-seed 9"), None, "", "", "").unwrap();
        written.advance(0.0);
        assert_eq!(stones(&written), seven);
        // It is the game's choice, not a part of a saved state.
        let state = plain.save_state();
        other.load_state(&state).unwrap();
        assert_eq!((other.vary_seed(), stones(&other)), (7, seven));
        // Where nothing varies, the seed is kept for a scene that will, and nothing is drawn anew.
        let mut bare = Player::load(RELOADED, None, "", "", "").unwrap();
        let pose = bare.pose();
        assert!(!bare.varies());
        assert_eq!(bare.set_vary_seed(7), Ok(false));
        assert_eq!((bare.pose(), bare.vary_seed()), (pose, 7));
        bare.reload(&src, None).unwrap();
        assert_eq!(stones(&bare), stones(&again));
    }

    /// [`RELOADED`] with its ball painted by a name of the palette that a theme changes.
    fn themed() -> String {
        format!("let skin = #5ee0a0\ntheme night {{\n  skin = #203040\n}}\ntheme empty {{\n}}{}", RELOADED.replace("fill #5ee0a0", "fill skin"))
    }

    #[test]
    fn a_theme_changes_the_look_and_nothing_that_plays() {
        let color = |p: &Player| p.frame().doc.nodes.iter().find(|n| n.id == "ball").unwrap().fill.map(|c| (c.r, c.g, c.b));
        let src = themed();
        let play = |switch: bool| {
            let mut p = Player::load(&src, None, "", "", "").unwrap();
            p.set_seed(5);
            p.set("power", 0.7).unwrap();
            p.fire("hurt").unwrap();
            let mut events = Vec::new();
            for step in 0..30 {
                // The theme is switched in the middle of a clip, with sparks in the air.
                if switch && step == 12 {
                    let pose = p.pose();
                    let (state, time, at) = (p.state(), p.time(), ball(&p));
                    assert_eq!(p.set_theme("night"), Ok(true));
                    assert_eq!((p.state(), p.time(), ball(&p), p.get("power")), (state, time, at, Some(0.7)));
                    assert_ne!(p.pose(), pose, "the new look is drawn");
                    assert_eq!((p.theme(), color(&p)), ("night", Some((0x20, 0x30, 0x40))));
                    assert_eq!(p.set_theme("night"), Ok(false));
                }
                events.extend(p.advance(1.0 / 60.0).events.into_iter().map(|e| e.name));
            }
            (p, events)
        };
        let (plain, plain_events) = play(false);
        let (mut night, night_events) = play(true);
        assert_eq!(plain.themes(), ["night", "empty"]);
        assert_eq!((plain.theme(), color(&plain)), ("", Some((0x5e, 0xe0, 0xa0))));
        // The same states, events, places and sparks: only the color differs.
        assert_eq!((night.state(), night.time(), night_events), (plain.state(), plain.time(), plain_events));
        let places = |p: &Player| p.frame().doc.nodes.iter().map(|n| (n.id.clone(), n.x, n.y, n.particles.clone())).collect::<Vec<_>>();
        assert!(places(&night) == places(&plain));
        // Back to the scene as written, the frame is the one of a player that never switched.
        assert_eq!(night.set_theme(""), Ok(true));
        assert!(*night.frame().doc == *plain.frame().doc);
        // A theme the board does not have is refused and changes nothing.
        let pose = night.pose();
        let err = night.set_theme("sepia").unwrap_err();
        assert!(err.contains("нет темы «sepia»; темы: night, empty"), "{err}");
        assert_eq!((night.pose(), night.theme()), (pose, ""));
        let mut bare = Player::load(RELOADED, None, "", "", "").unwrap();
        assert!(bare.themes().is_empty());
        assert!(bare.set_theme("night").unwrap_err().contains("у холста нет тем"));

        // A reload keeps the theme shown; a theme that is gone gives way to the scene as written.
        night.set_theme("night").unwrap();
        night.reload(&src.replace("#203040", "#102030"), None).unwrap();
        assert_eq!((night.theme(), color(&night)), ("night", Some((0x10, 0x20, 0x30))));
        night.reload(&src.replace("theme night {\n  skin = #203040\n}\n", ""), None).unwrap();
        assert_eq!((night.theme(), color(&night), night.themes()), ("", Some((0x5e, 0xe0, 0xa0)), vec!["empty".to_string()]));
        // The theme is not a part of a saved state: the state of one theme loads into another.
        let mut a = Player::load(&src, None, "", "", "").unwrap();
        a.advance(0.1);
        let saved = a.save_state();
        let mut b = Player::load(&src, None, "", "", "").unwrap();
        b.set_theme("night").unwrap();
        b.load_state(&saved).unwrap();
        assert_eq!((b.theme(), b.time(), ball(&b)), ("night", a.time(), ball(&a)));
    }

    #[test]
    fn a_reload_keeps_the_side_and_a_lone_animation_renamed() {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/directions.msc")).unwrap();
        let mut p = Player::load(&src, None, "", "Walker", "").unwrap();
        p.set("speed", 1.0).unwrap();
        p.advance(0.3);
        p.face_toward(-1.0, 0.0);
        let (side, anim, time) = (p.side(), p.animation(), p.time());
        p.reload(&src, None).unwrap();
        assert_eq!((p.side(), p.flipped(), p.animation(), p.time()), (side, true, anim, time));

        let clips = RELOADED.split("machine M").next().unwrap();
        let mut a = Player::load(clips, None, "", "", "Hit").unwrap();
        a.advance(0.25);
        a.reload(&clips.replace("anim Hit ", "anim Smack "), None).unwrap();
        assert_eq!((a.animation().as_str(), a.state().as_str()), ("Smack", "Smack"));
        assert!((a.time() - 0.25).abs() < 1e-9, "{}", a.time());
    }
}

/// The frame drawn by Vello on a video card matches the frame drawn on the CPU. Needs an adapter
/// (a software one such as lavapipe will do): without one the check says so and passes, unless
/// `MOTIF_NEED_GPU` is set.
#[cfg(all(test, feature = "vello"))]
mod vello_tests {
    use super::*;
    use motif_core::kurbo::Affine;
    use motif_render::vello::{self, AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, wgpu};

    fn gpu_render(frame: &Frame, scale: f64, width: u32, height: u32) -> Option<Vec<u8>> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
        let mut renderer = Renderer::new(&device, RendererOptions { antialiasing_support: AaSupport::area_only(), ..RendererOptions::default() }).ok()?;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut scene = vello::Scene::new();
        frame.scene(&mut scene, Affine::scale(scale), true);
        let params = RenderParams { base_color: vello::peniko::Color::from_rgba8(0, 0, 0, 255), width, height, antialiasing_method: AaConfig::Area };
        renderer.render_to_texture(&device, &queue, &scene, &view, &params).ok()?;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (width * height * 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = buffer.slice(..).get_mapped_range().ok()?.to_vec();
        Some(data)
    }

    #[test]
    fn a_frame_on_the_video_card_is_the_frame_on_the_cpu() {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/directions.msc")).unwrap();
        let mut p = Player::load(&src, None, "", "", "").unwrap();
        p.set("speed", 1.0).unwrap();
        p.advance(0.3);
        for side in ["right", "left"] {
            p.set_side(side).unwrap();
            let frame = p.frame();
            let (w, h) = p.size();
            // 256 pixels wide: rows copied off the card are whole multiples of 256 bytes.
            let scale = 256.0 / w;
            let cpu = frame.render(scale, true).unwrap();
            let (width, height) = (256, ((h * scale) as u32).min(cpu.height()));
            let Some(gpu) = gpu_render(&frame, scale, width, height) else {
                // CI sets MOTIF_NEED_GPU where it installs a software card: there a skip is a failure.
                assert!(std::env::var_os("MOTIF_NEED_GPU").is_none(), "нет видеокарты, а MOTIF_NEED_GPU требует её");
                eprintln!("нет видеокарты (даже программной): сравнение пропущено");
                return;
            };
            let mut off = 0usize;
            for y in 0..height as usize {
                for x in 0..width as usize {
                    let c = cpu.pixels()[y * cpu.width() as usize + x].demultiply();
                    let g = &gpu[(y * width as usize + x) * 4..][..3];
                    let d = (c.red() as i32 - g[0] as i32).abs().max((c.green() as i32 - g[1] as i32).abs()).max((c.blue() as i32 - g[2] as i32).abs());
                    off += (d > 24) as usize;
                }
            }
            // Only the soft edges may differ: Vello and tiny-skia smooth them each their own way.
            let share = off as f64 / (width * height) as f64;
            eprintln!("{side}: {:.3}% of pixels differ", share * 100.0);
            assert!(share < 0.01, "{side}: {:.2}% of pixels differ", share * 100.0);
        }
    }
}
