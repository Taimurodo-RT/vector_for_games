use super::editing_tests::fixture;
use super::*;
use crate::workspace::{Panel, Workspace};

fn frame(app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
    let ctx = app.ctx.clone();
    ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 850.0))), events, ..Default::default() }, |ui| {
        app.canvas_ui(ui, None);
        app.floating_inspector(&ctx);
    })
}
fn button(p: Pos2, pressed: bool, button: egui::PointerButton) -> egui::Event {
    egui::Event::PointerButton { pos: p, button, pressed, modifiers: Modifiers::NONE }
}
fn click(app: &mut App, p: Pos2, which: egui::PointerButton) {
    for pressed in [true, false] {
        frame(app, vec![egui::Event::PointerMoved(p), button(p, pressed, which)]).drop_without_applying_deltas();
    }
}
fn label(app: &mut App, label: &str) -> Pos2 {
    frame(app, vec![]).drop_without_applying_deltas();
    let out = frame(app, vec![]);
    let pos = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.job.text == label => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    });
    out.drop_without_applying_deltas();
    pos.unwrap_or_else(|| panic!("missing control {label}"))
}
fn ball(app: &mut App) -> Pos2 {
    frame(app, vec![]).drop_without_applying_deltas();
    let doc = app.display_doc();
    app.view.unwrap().to_screen(app.canvas_bounds, doc.world_transform(doc.index_of("ball").unwrap()) * Point::ZERO)
}

#[test]
fn drag_animated_ball_pauses_on_press_and_beats_its_motion_path() {
    for auto in [false, true] {
        let mut app = fixture(include_str!("../../../examples/bounce.msc"));
        app.set_workspace(crate::workspace::Workspace::Animate);
        app.select_anim("Idle".into());
        app.auto_key = auto;
        app.time = 0.3;
        app.motion_path = true;
        app.select_only(Some("ball".into()));
        app.snap = crate::snap::Snap::default();
        app.snap.free = true;
        app.snap.guides = false;
        let source = app.src.clone();
        let base = app.scene.doc.clone();
        let initial = app.display_doc().node("ball").unwrap().clone();
        let start = ball(&mut app);
        let end = start + vec2(76.0, -43.0);
        let zoom = app.view.unwrap().zoom as f64;
        app.playing = true;
        frame(&mut app, vec![egui::Event::PointerMoved(start), button(start, true, egui::PointerButton::Primary)]).drop_without_applying_deltas();
        assert!(!app.playing, "press must stop the clock before the drag threshold");
        frame(&mut app, vec![egui::Event::PointerMoved(end)]).drop_without_applying_deltas();
        assert!(matches!(app.drag, Some(DragOp::Move { .. })), "body must win over its trajectory");
        frame(&mut app, vec![button(end, false, egui::PointerButton::Primary)]).drop_without_applying_deltas();
        let shown = app.display_doc();
        let moved = shown.node("ball").unwrap();
        assert!((moved.x - initial.x - 76.0 / zoom).abs() < 0.1);
        assert!((moved.y - initial.y + 43.0 / zoom).abs() < 0.1);
        assert_eq!(app.time, 0.3);
        assert_eq!(app.scene.doc.nodes, base.nodes, "drawing must stay unchanged");
        if auto {
            assert_ne!(app.src, source);
            assert!(!app.has_draft_pose());
        } else {
            assert_eq!(app.src, source);
            app.toggle_playback();
            assert!(!app.playing && app.has_draft_pose() && app.play_needs_record, "Play must not lose a draft silently");
            app.record_draft_pose();
            assert!(!app.has_draft_pose());
            app.toggle_playback();
            assert!(app.playing);
        }
        let pose = app.current_anim().unwrap().pose(&app.scene.doc, 0.3);
        assert!((pose.node("ball").unwrap().x - moved.x).abs() < 0.1);
        assert!((pose.node("ball").unwrap().y - moved.y).abs() < 0.1);
        assert_eq!(app.undo.len(), 1, "one gesture / explicit pose record is one undo step");
        app.undo();
        assert_eq!(app.src, source);
    }
}

#[test]
fn context_inspector_stays_for_edits_and_closes_by_button_escape_or_outside() {
    for close in ["button", "escape", "outside"] {
        let mut app = fixture(include_str!("../../../examples/bounce.msc"));
        app.select_anim("Idle".into());
        app.auto_key = false;
        let original = app.src.clone();
        let p = ball(&mut app);
        click(&mut app, p, egui::PointerButton::Secondary);
        let item = label(&mut app, "Трансформация");
        click(&mut app, item, egui::PointerButton::Primary);
        assert!(app.floating.is_some());
        let auto = label(&mut app, "Автоключ");
        click(&mut app, auto, egui::PointerButton::Primary);
        assert!(app.auto_key && app.floating.is_some(), "using controls must keep the inspector open");
        // A press in the inspector must not move the object or create drawing edits.
        assert_eq!(app.src, original);
        assert!(app.drag.is_none());
        match close {
            "button" => {
                let p = label(&mut app, "×");
                click(&mut app, p, egui::PointerButton::Primary);
            }
            "escape" => {
                frame(&mut app, vec![egui::Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }])
                    .drop_without_applying_deltas();
            }
            _ => click(&mut app, pos2(15.0, 15.0), egui::PointerButton::Primary),
        }
        assert!(app.floating.is_none(), "close path: {close}");
        assert_eq!(app.src, original);
    }
}

#[test]
fn floating_key_command_records_without_closing_and_can_be_undone() {
    let mut app = fixture(include_str!("../../../examples/bounce.msc"));
    app.set_workspace(crate::workspace::Workspace::Animate);
    app.select_anim("Idle".into());
    app.time = 0.25;
    let source = app.src.clone();
    let p = ball(&mut app);
    click(&mut app, p, egui::PointerButton::Secondary);
    let item = label(&mut app, "Трансформация");
    click(&mut app, item, egui::PointerButton::Primary);
    let command = label(&mut app, "Записать ключи трансформации");
    click(&mut app, command, egui::PointerButton::Primary);
    assert!(app.floating.is_some());
    assert_ne!(app.src, source);
    let tracks = &app.current_anim().unwrap().tracks;
    for prop in [Prop::X, Prop::Y, Prop::Rotation, Prop::ScaleX, Prop::ScaleY] {
        assert!(tracks.iter().any(|t| t.node == "ball" && t.prop == prop && t.keys.iter().any(|k| (k.time - 0.25).abs() < 1e-6)));
    }
    assert_eq!(app.undo.len(), 1);
    app.undo();
    assert_eq!(app.src, source);
}

fn rendered_labels(app: &mut App) -> Vec<String> {
    let output = frame(app, vec![]);
    let labels = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
            _ => None,
        })
        .collect();
    output.drop_without_applying_deltas();
    labels
}

#[test]
fn category_popup_contains_only_fill_and_ignores_sidebar_fold_state() {
    let mut app = fixture(include_str!("../../../examples/bounce.msc"));
    app.ctx.data_mut(|d| d.insert_persisted(egui::Id::unique(("fold", "Заливка")), false));
    let p = ball(&mut app);
    click(&mut app, p, egui::PointerButton::Secondary);
    let item = label(&mut app, "Заливка");
    click(&mut app, item, egui::PointerButton::Primary);
    let labels = rendered_labels(&mut app);
    assert!(labels.iter().any(|s| s == "Заливка · ball"));
    assert!(labels.iter().any(|s| s.starts_with('#')), "fill controls must be open even when collapsed in the sidebar");
    assert!(!labels.iter().any(|s| s == "Толщина" || s == "Масшт. X" || s == "Параметры движения"));
    let bounds = app.ctx.memory(|m| m.area_rect(egui::Id::unique("object-inspector"))).unwrap();
    assert!(bounds.height() < 350.0, "one fill category should fit without a tall inspector: {bounds:?}");
    assert_eq!(app.ctx.data_mut(|d| d.get_persisted::<bool>(egui::Id::unique(("fold", "Заливка")))), Some(false));
}

#[test]
fn parameter_popup_is_scoped_to_one_control_and_ui_categories_stay_available() {
    use canvas_menu::InspectorCategory as Cat;
    let mut app = fixture(include_str!("../../../examples/character-anime.msc"));
    app.select_only(Some("portrait".into()));
    let categories = app.inspector_categories("portrait");
    assert!(categories.contains(&Cat::Parameter("turn".into())));
    assert!(categories.contains(&Cat::Parameter("blink".into())));
    let category = Cat::Parameter("blink".into());
    let ctx = app.ctx.clone();
    let output = ctx.run_ui(egui::RawInput::default(), |ui| app.props_contents(ui, Some(&category)));
    let labels: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(labels.contains(&"Моргание"));
    assert!(!labels.contains(&"Поворот лица") && !labels.contains(&"Взгляд"));
    output.drop_without_applying_deltas();
    app.profile = Some(Purpose::Game);
    assert!(app.inspector_categories("ui_test").contains(&Cat::Interface));
    assert!(app.inspector_categories("ui_test").contains(&Cat::Layout));
    assert!(!app.inspector_categories("ui_test").iter().any(|c| matches!(c, Cat::Parameter(_))));
}

#[test]
fn context_click_inside_selected_group_keeps_its_deformer_and_parameter_categories() {
    let mut app = fixture(include_str!("../../../examples/character-anime.msc"));
    app.select_only(Some("head".into()));
    frame(&mut app, vec![]).drop_without_applying_deltas();
    let doc = app.display_doc();
    let i = doc.index_of("face").unwrap();
    let at = app.view.unwrap().to_screen(app.canvas_bounds, doc.world_transform(i) * doc.map_lattice_point(i, Point::new(0.0, 100.0)));
    click(&mut app, at, egui::PointerButton::Secondary);
    assert_eq!(app.selected.as_deref(), Some("head"));
    let item = label(&mut app, "Деформер группы");
    click(&mut app, item, egui::PointerButton::Primary);
    let labels = rendered_labels(&mut app);
    assert!(labels.iter().any(|s| s == "Деформер группы · head"));
    assert!(labels.iter().any(|s| s == "Править сетку на холсте"));
    assert!(!labels.iter().any(|s| s == "Масшт. X"));
}

#[test]
fn motion_path_remains_pickable_over_an_unselected_background() {
    let mut app = fixture(
        "artboard \"Path\" 320x240\nrect bg at 160 120 size 320 240 fill #222222\nellipse ball at 60 100 size 20 fill #ff0000\nanim Move 1s {\nball.x 0: 60 | 1: 260\n}\n",
    );
    app.select_anim("Move".into());
    app.select_only(Some("ball".into()));
    app.motion_path = true;
    frame(&mut app, vec![]).drop_without_applying_deltas();
    let pos = app.view.unwrap().to_screen(app.canvas_bounds, Point::new(160.0, 100.0));
    click(&mut app, pos, egui::PointerButton::Primary);
    assert!((app.time - 0.5).abs() < 0.03, "trajectory on a background should still scrub: {}", app.time);
    assert!(app.undo.is_empty());
}

#[test]
fn focus_keeps_animation_timeline_and_preview_layout_preserves_canvas() {
    let mut app = fixture(include_str!("../../../examples/bounce.msc"));
    app.set_workspace(Workspace::Animate);
    let saved = app.panels.settings.clone();
    app.panels.toggle_focus();
    assert!(app.panels.layout().timeline);
    assert!(!app.panels.layout().inspector && !app.panels.layout().preview);
    app.panels.toggle_focus();
    assert_eq!(app.panels.settings, saved);
    app.panels.set(Panel::Preview, true);
    for size in [vec2(900.0, 560.0), vec2(1366.0, 768.0), vec2(1920.0, 1080.0)] {
        let ctx = app.ctx.clone();
        for _ in 0..2 {
            ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() }, |ui| {
                egui::Panel::top("top").exact_size(80.0).show(ui, |ui| app.top_bar(ui));
                app.workspace_panels(ui);
                let canvas = ui.available_rect_before_wrap();
                assert!(canvas.width() >= 315.0 && canvas.height() >= 215.0, "{size:?}: {canvas:?}");
            })
            .drop_without_applying_deltas();
        }
    }
    assert!(app.undo.is_empty());
}

#[test]
fn game_marks_are_set_in_the_inspector_and_an_area_is_dashed_not_painted() {
    let mut app = fixture(include_str!("../../../examples/bounce.msc"));
    app.auto_key = false;
    let p = ball(&mut app);
    click(&mut app, p, egui::PointerButton::Secondary);
    let item = label(&mut app, "Для игры");
    click(&mut app, item, egui::PointerButton::Primary);
    let area = label(&mut app, "Область");
    click(&mut app, area, egui::PointerButton::Primary);
    let line = |app: &App| app.src.lines().find(|l| l.trim_start().starts_with("ellipse ball")).unwrap().to_string();
    assert!(line(&app).split_whitespace().any(|w| w == "area"), "{}", line(&app));
    let doc = app.display_doc();
    let i = doc.index_of("ball").unwrap();
    assert!(doc.nodes[i].area && motif_render::node_ops(&doc, i).is_empty(), "an area is never painted");
    let socket = label(&mut app, "Точка крепления");
    click(&mut app, socket, egui::PointerButton::Primary);
    assert!(line(&app).split_whitespace().any(|w| w == "socket"), "{}", line(&app));
    // On the canvas: the point's name by its cross.
    app.floating = None;
    let _ = label(&mut app, "Мяч");
    // Unticked, the flag leaves the line.
    let p = ball(&mut app);
    click(&mut app, p, egui::PointerButton::Secondary);
    let item = label(&mut app, "Для игры");
    click(&mut app, item, egui::PointerButton::Primary);
    let area = label(&mut app, "Область");
    click(&mut app, area, egui::PointerButton::Primary);
    assert!(!line(&app).split_whitespace().any(|w| w == "area"), "{}", line(&app));
}

fn window_frame(app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
    let ctx = app.ctx.clone();
    ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 850.0))), events, ..Default::default() }, |_| {
        app.game_window(&ctx);
    })
}
fn window_text(app: &mut App, starts: &str) -> Pos2 {
    window_frame(app, vec![]).drop_without_applying_deltas();
    let out = window_frame(app, vec![]);
    let pos = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.job.text.starts_with(starts) => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    });
    out.drop_without_applying_deltas();
    pos.unwrap_or_else(|| panic!("missing {starts}"))
}

#[test]
fn the_game_panel_lists_what_the_game_binds_to_and_leads_to_it() {
    let mut app = fixture(include_str!("../../../examples/bones.msc"));
    app.show_game = true;
    let _ = window_text(&mut app, "Кости · 480×360");
    let _ = window_text(&mut app, "Wave · 2 с · повтор · id c9h4");
    // A point of the board selects it.
    let grip = window_text(&mut app, "grip (Хват)");
    for pressed in [true, false] {
        window_frame(&mut app, vec![egui::Event::PointerMoved(grip), button(grip, pressed, egui::PointerButton::Primary)]).drop_without_applying_deltas();
    }
    assert_eq!(app.selected.as_deref(), Some("grip"));
    // An animation opens in Animate.
    let wave = window_text(&mut app, "Wave · 2 с");
    for pressed in [true, false] {
        window_frame(&mut app, vec![egui::Event::PointerMoved(wave), button(wave, pressed, egui::PointerButton::Primary)]).drop_without_applying_deltas();
    }
    assert_eq!(app.anim.as_deref(), Some("Wave"));
    assert_eq!(app.panels.settings.workspace, Workspace::Animate);
}

#[test]
fn a_scene_tried_on_a_socket_is_held_by_its_own_point_and_follows_the_animation() {
    let mut app = fixture(include_str!("../../../examples/bones.msc"));
    let sword = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/sword.msc"));
    app.try_on("hand", sword);
    assert!(app.tryon.is_empty() && app.status.contains("hand"), "only an attachment point holds: {}", app.status);
    app.try_on("grip", sword);
    assert_eq!(app.tryon.len(), 1);
    let worn = &app.tryon[0];
    let held = worn.doc.world_transform(worn.doc.index_of("handle").unwrap()) * Point::ZERO;
    app.set_workspace(Workspace::Animate);
    app.select_anim("Wave".into());
    let mut places = Vec::new();
    for t in [0.0, 0.7] {
        app.time = t;
        let doc = app.display_doc();
        let grip = doc.world_transform(doc.index_of("grip").unwrap()) * Point::ZERO;
        let at = app.tryon[0].placed(&doc).unwrap();
        // The sword's own handle lands on the hand's grip.
        assert!((at * held - grip).hypot() < 1e-6, "{:?} vs {grip:?}", at * held);
        places.push(at);
    }
    assert_ne!(places[0], places[1], "the sword goes with the arm");
    // Hung again: one scene per point; never in the file.
    app.try_on("grip", sword);
    assert_eq!(app.tryon.len(), 1);
    assert!(!app.src.contains("sword"));
    // The point gone from the scene: nothing is drawn, nothing breaks.
    let gone = app.display_doc();
    let mut gone = gone.clone();
    let i = gone.index_of("grip").unwrap();
    gone.nodes[i].socket = false;
    assert!(app.tryon[0].placed(&gone).is_none());
}

fn timeline_frame(app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
    let ctx = app.ctx.clone();
    ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 400.0))), events, ..Default::default() }, |ui| {
        app.timeline(ui);
    })
}
fn timeline_text(app: &mut App, text: &str) -> Pos2 {
    timeline_frame(app, vec![]).drop_without_applying_deltas();
    let out = timeline_frame(app, vec![]);
    let pos = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.job.text == text => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    });
    out.drop_without_applying_deltas();
    pos.unwrap_or_else(|| panic!("missing {text}"))
}
fn timeline_click(app: &mut App, p: Pos2, which: egui::PointerButton) {
    for pressed in [true, false] {
        timeline_frame(app, vec![egui::Event::PointerMoved(p), button(p, pressed, which)]).drop_without_applying_deltas();
    }
}

#[test]
fn event_data_is_written_from_the_flag_menu() {
    let mut app = fixture(include_str!("../../../examples/machine.msc"));
    app.set_workspace(Workspace::Animate);
    app.select_anim("Jump".into());
    let line = |app: &App| app.src.lines().find(|l| l.trim_start().starts_with("event push")).unwrap().trim().to_string();
    assert_eq!(line(&app), "event push 0.1 force=1.5 id=fg3h");
    // The menu shows the data there is; a field is added to it.
    let flag = timeline_text(&mut app, "push");
    timeline_click(&mut app, flag, egui::PointerButton::Secondary);
    let _ = timeline_text(&mut app, "force");
    let add = timeline_text(&mut app, "+ Поле");
    timeline_click(&mut app, add, egui::PointerButton::Primary);
    for (hint, typed) in [("имя", "power"), ("2, true, left", "3")] {
        let field = timeline_text(&mut app, hint);
        timeline_click(&mut app, field, egui::PointerButton::Primary);
        timeline_frame(&mut app, vec![egui::Event::Text(typed.into())]).drop_without_applying_deltas();
    }
    let save = timeline_text(&mut app, "Сохранить данные");
    timeline_click(&mut app, save, egui::PointerButton::Primary);
    assert_eq!(line(&app), "event push 0.1 force=1.5 power=3 id=fg3h");
    let push = app.scene.doc.animation("Jump").unwrap().events.iter().find(|e| e.name == "push").unwrap().clone();
    use motif_core::EventValue::Number;
    assert_eq!(push.data, [("force".to_string(), Number(1.5)), ("power".to_string(), Number(3.0))]);
    // Opened again, a field is taken away.
    // A menu opens under a pointer that rests on the flag first, as a hand does.
    timeline_frame(&mut app, vec![egui::Event::PointerMoved(flag)]).drop_without_applying_deltas();
    timeline_click(&mut app, flag, egui::PointerButton::Secondary);
    let remove = timeline_text(&mut app, "×");
    timeline_click(&mut app, remove, egui::PointerButton::Primary);
    let save = timeline_text(&mut app, "Сохранить данные");
    timeline_click(&mut app, save, egui::PointerButton::Primary);
    assert_eq!(line(&app), "event push 0.1 power=3 id=fg3h");
}

fn morph_panel(app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
    let ctx = app.ctx.clone();
    let category = canvas_menu::InspectorCategory::Morph;
    ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(340.0, 900.0))), events, ..Default::default() }, |ui| {
        app.props_contents(ui, Some(&category));
    })
}
fn morph_panel_text(app: &mut App, text: &str) -> (Pos2, Option<Pos2>) {
    morph_panel(app, vec![]).drop_without_applying_deltas();
    let out = morph_panel(app, vec![]);
    let find = |want: &str| {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == want => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        })
    };
    let pos = find(text).unwrap_or_else(|| panic!("missing {text}"));
    // A «×» on the same row, if there is one.
    let cross = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.job.text == "×" && (t.pos.y + t.galley.size().y * 0.5 - pos.y).abs() < 10.0 => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    });
    out.drop_without_applying_deltas();
    (pos, cross)
}
fn morph_panel_click(app: &mut App, p: Pos2) {
    for pressed in [true, false] {
        morph_panel(app, vec![egui::Event::PointerMoved(p), button(p, pressed, egui::PointerButton::Primary)]).drop_without_applying_deltas();
    }
}

#[test]
fn morph_marks_are_placed_with_two_clicks_and_taken_off_in_the_panel() {
    let src = "path mouth at 200 150 d \"M -40 0 C -20 -4 20 -4 40 0 C 20 4 -20 4 -40 0 Z\" forms \"M 30 -10 C 15 14 -15 14 -30 -10 C -15 -22 15 -22 30 -10 Z\" fill #9d3b5a\n";
    let mut app = fixture(src);
    app.select_only(Some("mouth".into()));
    let (on, _) = morph_panel_text(&mut app, "Ставить на холсте");
    morph_panel_click(&mut app, on);
    assert!(app.marking.is_some());
    let at = |app: &mut App, x: f64, y: f64| {
        frame(app, vec![]).drop_without_applying_deltas();
        let doc = app.display_doc();
        app.view.unwrap().to_screen(app.canvas_bounds, doc.world_transform(doc.index_of("mouth").unwrap()) * Point::new(x, y))
    };
    // The left corner of the shut mouth, then the left corner of the open one.
    let p = at(&mut app, -40.0, 0.0);
    click(&mut app, p, egui::PointerButton::Primary);
    assert!(app.marking.as_ref().unwrap().pending.is_some(), "{}", app.status);
    assert_eq!(app.scene.doc.node("mouth").unwrap().morph_links.len(), 0, "half a mark is not written");
    let p = at(&mut app, -30.0, -10.0);
    click(&mut app, p, egui::PointerButton::Primary);
    assert!(app.src.contains("match \"0>1 0:0=0:0.534\""), "{}", app.src);
    // Right corner to right corner: the open mouth starts there.
    let p = at(&mut app, 40.0, 0.0);
    click(&mut app, p, egui::PointerButton::Primary);
    let p = at(&mut app, 30.0, -10.0);
    click(&mut app, p, egui::PointerButton::Primary);
    assert!(app.src.contains("match \"0>1 0:0=0:0.534 0:0.5=0:0\""), "{}", app.src);
    assert_eq!(app.scene.doc.node("mouth").unwrap().morph_links.len(), 2);
    // A click away from both outlines places nothing, and the shape stays selected.
    let p = at(&mut app, 0.0, 60.0);
    click(&mut app, p, egui::PointerButton::Primary);
    assert!(app.marking.as_ref().unwrap().pending.is_none() && app.selected.as_deref() == Some("mouth"));
    // The panel lists them; × takes one off.
    let (_, cross) = morph_panel_text(&mut app, "1. кусок 0 · 0 → кусок 0 · 0.534");
    morph_panel_click(&mut app, cross.expect("× next to the first mark"));
    assert!(app.src.contains("match \"0>1 0:0.5=0:0\""), "{}", app.src);
    // Done: the canvas selects again.
    let (done, _) = morph_panel_text(&mut app, "Готово");
    morph_panel_click(&mut app, done);
    assert!(app.marking.is_none());
}

#[test]
fn a_breakdown_keys_the_selected_node_halfway_in_one_undo_step() {
    let mut app =
        fixture("artboard \"A\" 200x200\nrect a at 0 0 size 10 10\nrect b at 0 0 size 10 10\nanim Go 2s {\n  a.x 0: 0 | 1: 100\n  b.y 0: 10 | 2: 30\n}\n");
    app.set_workspace(Workspace::Animate);
    app.select_anim("Go".into());
    app.playing = false;
    app.time = 0.5;
    app.selected = Some("a".into());
    app.key_breakdown(0.5);
    let key = |app: &App, node: &str| {
        let track = app.current_anim().unwrap().tracks.iter().find(|t| t.node == node).unwrap().clone();
        track.keys.iter().find(|k| (k.time - 0.5).abs() < 1e-9).map(|k| k.value)
    };
    assert_eq!(key(&app, "a"), Some(motif_core::Value::Num(50.0)), "{}", app.src);
    assert_eq!(key(&app, "b"), None, "only the selected node");
    assert_eq!(app.undo.len(), 1);
    // Without a selection, the whole pose.
    app.selected = None;
    app.time = 0.25;
    app.key_breakdown(0.5);
    assert_eq!(app.undo.len(), 2);
    assert!(app.src.contains("b.y 0: 10 | 0.25: 20 | 2: 30"), "{}", app.src);
}
