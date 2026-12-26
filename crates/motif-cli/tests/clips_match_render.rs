//! A baked clip draws the same picture as Motif: the frame is rebuilt from the file alone (each
//! part a path placed by its transform and coloured by its tint, nothing of the rig) and
//! compared with `render_cpu` of the posed scene.

use motif_core::kurbo::{Affine, BezPath};
use motif_core::{Color, Document, Node, ShapeKind};
use motif_render::{CpuOptions, render_cpu};
use motif_script::ClipsFile;

/// The value of a track at frame `f`: one value means the whole clip.
fn at<T: Clone>(v: &[T], f: usize) -> T {
    v[f.min(v.len() - 1)].clone()
}

fn rgba(s: &str) -> Color {
    let c = Color::from_hex(&s[..7]).unwrap();
    Color { a: u8::from_str_radix(&s[7..9], 16).unwrap(), ..c }
}

/// The scene as the engine would draw it from the file at frame `f` of clip `clip`.
fn rebuilt(file: &ClipsFile, board: &Document, clip: usize, f: usize) -> Document {
    let mut doc = Document::new(board.artboard.clone());
    let down = Affine::translate((0.0, file.size[1])) * Affine::FLIP_Y;
    for (k, part) in file.parts.iter().enumerate() {
        let track = &file.clips[clip].tracks[k];
        let morph = if track.morph.is_empty() { 0.0 } else { at(&track.morph, f) };
        let contour = &part.contours[morph.round() as usize];
        let mut n = Node::new(format!("p{k}"), ShapeKind::Path);
        n.geometry = BezPath::from_svg(contour).unwrap();
        n.even_odd = part.fill_rule == "evenodd";
        let tint = rgba(&at(&track.tint, f));
        n.fill = Some(tint);
        n.stroke = None;
        n.stroke_width = 0.0;
        // The contour is y up and the transform takes it to the board (y up); `down` turns the board
        // back to Motif's y down.
        n.warp = Some(down * Affine::new(at(&track.transform, f)));
        doc.nodes.push(n);
    }
    doc
}

#[test]
fn the_baked_hero_draws_like_motif() {
    let board = motif_script::parse(include_str!("../../../examples/character-platformer.msc")).unwrap().doc;
    let (file, _) = motif_script::reyvec_clips(&board, 30.0);
    let opts = CpuOptions { scale: 1.0, antialias: true, background: true };
    for (clip, f) in [(1, 0), (1, 6), (2, 9), (3, 15)] {
        let anim = &board.animations[clip];
        let posed = anim.pose(&board, (f as f64 / file.fps).min(anim.duration));
        let want = render_cpu(&posed, opts).unwrap();
        let got = render_cpu(&rebuilt(&file, &board, clip, f), opts).unwrap();
        let far = want
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(got.data().as_chunks::<4>().0)
            .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 48))
            .count();
        let total = (want.width() * want.height()) as usize;
        if let Ok(dir) = std::env::var("CLIPS_DUMP") {
            want.save_png(format!("{dir}/want-{clip}-{f}.png")).unwrap();
            got.save_png(format!("{dir}/got-{clip}-{f}.png")).unwrap();
        }
        // Only edges where Motif fades a whole group at once, and the file fades each part, may differ.
        assert!(far * 1000 < total, "{} frame {f}: {far} of {total} pixels differ", anim.name);
    }
}
