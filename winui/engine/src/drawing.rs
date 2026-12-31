//! One set of paths, arrowheads and line breaks for the native canvas and both exports.
use crate::board::{Board, Color, Id, Kind, Node};
use ab_glyph::{Font, FontRef};
use emath::{Pos2, Rect, Vec2, pos2, vec2};
use serde::Serialize;
use std::f32::consts::PI;
use std::sync::OnceLock;

pub trait Surface {
    fn begin(&mut self, _id: Id, _rect: Rect) {}
    fn path(&mut self, points: &[Pos2], fill: Option<Color>, color: Color, width: f32);
    fn text(&mut self, bounds: Rect, center: Pos2, line: &str, size: f32, color: Color);
}

pub fn bounds(r: Rect) -> [f32; 4] {
    [r.left(), r.top(), r.width(), r.height()]
}

#[derive(Serialize)]
pub struct Figure {
    id: Id,
    rect: [f32; 4],
    paths: Vec<Path>,
    lines: Vec<Line>,
}

#[derive(Serialize)]
struct Path {
    points: Vec<[f32; 2]>,
    fill: Option<Color>,
    color: Color,
    width: f32,
}

#[derive(Serialize)]
struct Line {
    rect: [f32; 4],
    text: String,
    size: f32,
    color: Color,
}

impl Surface for Vec<Figure> {
    fn begin(&mut self, id: Id, rect: Rect) {
        self.push(Figure {
            id,
            rect: bounds(rect),
            paths: vec![],
            lines: vec![],
        });
    }

    fn path(&mut self, points: &[Pos2], fill: Option<Color>, color: Color, width: f32) {
        self.last_mut().unwrap().paths.push(Path {
            points: points.iter().map(|p| [p.x, p.y]).collect(),
            fill,
            color,
            width,
        });
    }

    fn text(&mut self, area: Rect, center: Pos2, line: &str, size: f32, color: Color) {
        self.last_mut().unwrap().lines.push(Line {
            rect: [
                area.left(),
                center.y - size * 0.625,
                area.width(),
                size * 1.25,
            ],
            text: line.into(),
            size,
            color,
        });
    }
}

fn arc(c: Pos2, radius: Vec2, start: f32, sweep: f32, n: usize) -> impl Iterator<Item = Pos2> {
    (0..=n).map(move |i| c + radius * Vec2::angled(start + sweep * i as f32 / n as f32))
}

fn rounded(rect: Rect, radius: f32) -> Vec<Pos2> {
    let r = rect.shrink(radius);
    [
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
        r.right_top(),
    ]
    .into_iter()
    .enumerate()
    .flat_map(|(i, p)| arc(p, Vec2::splat(radius), i as f32 * PI / 2., PI / 2., 7))
    .collect()
}

fn label(out: &mut impl Surface, rect: Rect, text: &str, mut size: f32, color: Color) {
    if text.is_empty() {
        return;
    }
    static FONT: OnceLock<FontRef<'static>> = OnceLock::new();
    let font =
        FONT.get_or_init(|| FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).unwrap());
    let advance =
        |ch| font.h_advance_unscaled(font.glyph_id(ch)) / font.units_per_em().unwrap_or(1000.);
    let mut lines = Vec::new();
    loop {
        lines.clear();
        let max = rect.width() * 0.95 / size;
        for paragraph in text.lines() {
            let mut line = String::new();
            let mut w = 0.;
            for word in paragraph.split_whitespace() {
                if w > 0. {
                    if w + advance(' ') + word.chars().map(advance).sum::<f32>() > max {
                        lines.push(std::mem::take(&mut line));
                        w = 0.;
                    } else {
                        line.push(' ');
                        w += advance(' ');
                    }
                }
                for ch in word.chars() {
                    if w + advance(ch) > max && w > 0. {
                        lines.push(std::mem::take(&mut line));
                        w = 0.;
                    }
                    w += advance(ch);
                    line.push(ch);
                }
            }
            lines.push(line);
        }
        let capacity = ((rect.height() / (1.25 * size)) as usize).max(1);
        if lines.len() <= capacity {
            break;
        }
        if size <= 7. {
            lines.truncate(capacity);
            lines[capacity - 1].pop();
            lines[capacity - 1].push('…');
            break;
        }
        size = (size * 0.88).max(7.);
    }
    for (i, line) in lines.iter().enumerate() {
        let center =
            rect.center() + vec2(0., (i as f32 + 0.5 - lines.len() as f32 / 2.) * size * 1.25);
        out.text(rect, center, line, size, color);
    }
}

fn shape(out: &mut impl Surface, n: &Node) {
    let r = n.rect;
    out.begin(n.id, r);
    let (a, b, c, d) = (
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    );
    let outline = match n.kind {
        Kind::Process => rounded(r, 10.),
        Kind::Service => vec![a, b, c, d],
        Kind::Decision => vec![
            r.center_top(),
            r.right_center(),
            r.center_bottom(),
            r.left_center(),
        ],
        Kind::Terminal => rounded(r, r.width().min(r.height()) * 0.49),
        Kind::Topic => arc(r.center(), r.size() * 0.5, 0., 2. * PI, 48).collect(),
        Kind::Input => {
            let slant = vec2(r.width() * 0.12, 0.);
            vec![a + slant, b, c - slant, d]
        }
        Kind::Note => vec![a, b, c - vec2(0., 16.), c - vec2(16., 0.), d],
        Kind::Database => {
            let ry = r.height() * 0.12;
            let radius = vec2(r.width() / 2., ry);
            arc(r.center_top() + vec2(0., ry), radius, PI, PI, 24)
                .chain(arc(r.center_bottom() - vec2(0., ry), radius, 0., PI, 24))
                .collect()
        }
        Kind::Text => vec![],
    };
    if !outline.is_empty() {
        out.path(&outline, Some(n.fill), n.color, 2.);
    }
    match n.kind {
        Kind::Service => out.path(&[a + vec2(0., 10.), b + vec2(0., 10.)], None, n.color, 1.5),
        Kind::Note => out.path(
            &[c - Vec2::splat(16.), c - vec2(0., 16.), c - vec2(16., 0.)],
            Some([255; 3]),
            n.color,
            1.5,
        ),
        Kind::Database => {
            let ry = 0.12 * r.height();
            let lid = arc(
                pos2(r.center().x, r.top() + ry),
                vec2(r.width() / 2., ry),
                0.,
                PI,
                24,
            );
            out.path(&lid.collect::<Vec<_>>(), None, n.color, 1.7);
        }
        _ => {}
    }
    label(out, n.text_box(), &n.text, n.font, n.color);
}

pub fn paint(board: &Board, out: &mut impl Surface) {
    paint_where(board, out, |_| true);
}

pub fn paint_where(board: &Board, out: &mut impl Surface, include: impl Fn(Id) -> bool) {
    let nodes = board.index();
    for link in board.links.iter().filter(|link| include(link.id)) {
        let points = link.route(nodes[&link.from], nodes[&link.to]);
        let caption = link.caption_box(&points);
        let mut area = Rect::from_points(&points).expand(4.);
        if !link.caption.is_empty() {
            area = area.union(caption);
        }
        out.begin(link.id, area);
        out.path(&points, None, link.color, 2.2);
        let tip = points[points.len() - 1];
        if link.arrow
            && let Some(p) = points.iter().rev().find(|p| p.distance(tip) > 0.01)
        {
            let dir = (tip - *p).normalized();
            let base = tip - dir * 11.;
            let wing = dir.rot90() * 4.5;
            out.path(
                &[tip, base + wing, base - wing],
                Some(link.color),
                link.color,
                1.,
            );
        }
        if !link.caption.is_empty() {
            out.path(&rounded(caption, 6.), Some([255; 3]), [255; 3], 1.);
            label(out, caption.shrink(2.), &link.caption, 15., link.color);
        }
    }
    for node in board.nodes.iter().filter(|node| include(node.id)) {
        shape(out, node);
    }
    for ink in board.ink.iter().filter(|ink| include(ink.id)) {
        out.begin(ink.id, ink.bounds());
        out.path(&ink.points, None, ink.color, ink.width);
    }
}
