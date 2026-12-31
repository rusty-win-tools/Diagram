use crate::board::{Board, Color, Kind, Node};
use ab_glyph::{Font, FontRef};
use emath::{Pos2, Rect, Vec2, vec2};
use pulse_ui::egui::{Align2, Color32, FontId, Painter, Shape, Stroke};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::OnceLock;

pub const PAPER: Color = [255, 255, 255];

pub fn rgb(c: Color) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub trait Surface {
    fn path(&mut self, points: &[Pos2], fill: Option<Color>, color: Color, width: f32);
    fn text(&mut self, bounds: Rect, center: Pos2, line: &str, size: f32, color: Color);
    fn visible(&self, _bounds: Rect) -> bool {
        true
    }
}

#[derive(Clone, Copy)]
pub struct View {
    pub origin: Pos2,
    pub zoom: f32,
}

impl View {
    pub fn world(self, point: Pos2) -> Pos2 {
        ((point - self.origin) / self.zoom).to_pos2()
    }
    pub fn screen(self, point: Pos2) -> Pos2 {
        self.origin + point.to_vec2() * self.zoom
    }
    pub fn rect(self, r: Rect) -> Rect {
        Rect::from_min_max(self.screen(r.min), self.screen(r.max))
    }
}

pub struct Screen<'a> {
    pub painter: &'a Painter,
    pub view: View,
}

impl Surface for Screen<'_> {
    fn path(&mut self, points: &[Pos2], fill: Option<Color>, color: Color, width: f32) {
        let poly = points
            .iter()
            .map(|&point| self.view.screen(point))
            .collect();
        let stroke = Stroke::new((width * self.view.zoom).max(0.5), rgb(color));
        self.painter.add(match fill {
            Some(c) => Shape::convex_polygon(poly, rgb(c), stroke),
            None => Shape::line(poly, stroke),
        });
    }

    fn text(&mut self, bounds: Rect, center: Pos2, line: &str, size: f32, color: Color) {
        if size * self.view.zoom >= 3. {
            self.painter.with_clip_rect(self.view.rect(bounds)).text(
                self.view.screen(center),
                Align2::CENTER_CENTER,
                line,
                FontId::proportional(size * self.view.zoom),
                rgb(color),
            );
        }
    }

    fn visible(&self, bounds: Rect) -> bool {
        self.painter
            .clip_rect()
            .intersects(self.view.rect(bounds).expand(4.))
    }
}

fn arc(
    center: Pos2,
    radius: Vec2,
    start: f32,
    end: f32,
    steps: usize,
) -> impl Iterator<Item = Pos2> {
    (0..=steps).map(move |i| {
        let angle = start + (end - start) * i as f32 / steps as f32;
        center + vec2(angle.cos(), angle.sin()) * radius
    })
}

fn rounded(r: Rect, radius: f32) -> Vec<Pos2> {
    let inner = r.shrink(radius);
    [
        inner.right_bottom(),
        inner.left_bottom(),
        inner.left_top(),
        inner.right_top(),
    ]
    .into_iter()
    .enumerate()
    .flat_map(|(i, c)| {
        let a = i as f32 * FRAC_PI_2;
        arc(c, Vec2::splat(radius), a, a + FRAC_PI_2, 7)
    })
    .collect()
}

fn wrap(text: &str, width: f32, size: f32) -> Vec<String> {
    static FONT: OnceLock<FontRef<'static>> = OnceLock::new();
    let font =
        FONT.get_or_init(|| FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).unwrap());
    let em = size / font.units_per_em().unwrap_or(1000.);
    let advance = |c| font.h_advance_unscaled(font.glyph_id(c)) * em;
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut used = 0.;
        for word in paragraph.split_whitespace() {
            let word_width: f32 = word.chars().map(advance).sum();
            if used > 0. && used + advance(' ') + word_width > width {
                lines.push(std::mem::take(&mut line));
                used = 0.;
            }
            if used > 0. {
                line.push(' ');
                used += advance(' ');
            }
            for ch in word.chars() {
                let next = advance(ch);
                if used > 0. && used + next > width {
                    lines.push(std::mem::take(&mut line));
                    used = 0.;
                }
                line.push(ch);
                used += next;
            }
        }
        lines.push(line);
    }
    lines
}

fn label(out: &mut impl Surface, r: Rect, text: &str, font: f32, color: Color) {
    if text.is_empty() {
        return;
    }
    let mut size = font;
    let mut lines;
    loop {
        lines = wrap(text, r.width() * 0.95, size);
        if lines.len() as f32 * size * 1.25 <= r.height() || size <= 7. {
            break;
        }
        size = (size * 0.88).max(7.);
    }
    let count = ((r.height() / (size * 1.25)).floor() as usize).max(1);
    if lines.len() > count {
        lines.truncate(count);
        let last = &mut lines[count - 1];
        last.pop();
        last.push('…');
    }
    for (i, line) in lines.iter().enumerate() {
        let dy = (i as f32 - (lines.len() - 1) as f32 * 0.5) * size * 1.25;
        out.text(r, r.center() + vec2(0., dy), line, size, color);
    }
}

fn node(out: &mut impl Surface, n: &Node) {
    let r = n.rect;
    let tl = r.left_top();
    let tr = r.right_top();
    let br = r.right_bottom();
    let bl = r.left_bottom();
    let color = n.color;
    let fill = Some(n.fill);
    match n.kind {
        Kind::Decision => out.path(
            &[
                r.center_top(),
                r.right_center(),
                r.center_bottom(),
                r.left_center(),
            ],
            fill,
            color,
            2.,
        ),
        Kind::Input => {
            let inset = vec2(r.width() * 0.12, 0.);
            out.path(&[tl + inset, tr, br - inset, bl], fill, color, 2.);
        }
        Kind::Topic => {
            let points: Vec<_> = arc(r.center(), r.size() * 0.5, 0., TAU, 48)
                .take(48)
                .collect();
            out.path(&points, fill, color, 2.);
        }
        Kind::Terminal => out.path(
            &rounded(r, r.width().min(r.height()) * 0.49),
            fill,
            color,
            2.,
        ),
        Kind::Note => {
            let a = br - vec2(0., 16.);
            let b = br - vec2(16., 0.);
            let c = br - vec2(16., 16.);
            out.path(&[tl, tr, a, b, bl], fill, color, 1.5);
            out.path(&[c, a, b], Some(PAPER), color, 1.5);
        }
        Kind::Database => {
            let radius = vec2(r.width() * 0.5, r.height() * 0.12);
            let top = r.center_top() + vec2(0., radius.y);
            let bottom = r.center_bottom() - vec2(0., radius.y);
            let outline: Vec<_> = arc(top, radius, PI, TAU, 24)
                .chain(arc(bottom, radius, 0., PI, 24))
                .collect();
            out.path(&outline, fill, color, 2.);
            let lid: Vec<_> = arc(top, radius, 0., PI, 24).collect();
            out.path(&lid, None, color, 1.7);
        }
        Kind::Service => {
            out.path(&[tl, tr, br, bl], fill, color, 2.);
            out.path(&[tl + vec2(0., 10.), tr + vec2(0., 10.)], None, color, 1.5);
        }
        Kind::Process => out.path(&rounded(r, 10.), fill, color, 2.),
        Kind::Text => {}
    }
    label(out, n.text_box(), &n.text, n.font, n.color);
}

pub fn paint(board: &Board, out: &mut impl Surface) {
    let nodes = board.index();
    for edge in &board.links {
        let path = edge.route(nodes[&edge.from], nodes[&edge.to]);
        out.path(&path, None, edge.color, 2.2);
        let tip = *path.last().unwrap();
        if edge.arrow
            && let Some(&p) = path.iter().rev().find(|p| p.distance(tip) > 0.01)
        {
            let dir = (tip - p).normalized();
            let side = vec2(-dir.y, dir.x) * 4.5;
            let base = tip - dir * 11.;
            out.path(
                &[tip, base + side, base - side],
                Some(edge.color),
                edge.color,
                1.,
            );
        }
        if !edge.caption.is_empty() {
            let rect = edge.caption_box(&path);
            out.path(&rounded(rect, 6.), Some(PAPER), PAPER, 1.);
            label(out, rect.shrink(2.), &edge.caption, 15., edge.color);
        }
    }
    for n in &board.nodes {
        if out.visible(n.rect) {
            node(out, n);
        }
    }
    for s in &board.ink {
        if out.visible(s.bounds()) {
            out.path(&s.points, None, s.color, s.width);
        }
    }
}
