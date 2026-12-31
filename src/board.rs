use anyhow::{Result, ensure};
use emath::{Pos2, Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};

pub type Id = u32;
pub type Selection = BTreeSet<Id>;
pub type Color = [u8; 3];
pub const INK: Color = [33, 54, 82];
pub const TEAL: Color = [173, 241, 225];
pub const BLUE: Color = [193, 224, 255];
pub const GOLD: Color = [255, 231, 158];
pub const PINK: Color = [255, 196, 209];
pub const LILAC: Color = [220, 211, 255];
pub const MIN_SIZE: Vec2 = vec2(52., 32.);
pub const MAX_SIZE: Vec2 = vec2(3000., 3000.);
pub const MAX_POINTS: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Process,
    Decision,
    Terminal,
    Input,
    Service,
    Database,
    Topic,
    Note,
    Text,
}

impl Kind {
    pub const ALL: [Self; 9] = [
        Self::Process,
        Self::Decision,
        Self::Terminal,
        Self::Input,
        Self::Service,
        Self::Database,
        Self::Topic,
        Self::Note,
        Self::Text,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Process => "Process",
            Self::Decision => "Decision",
            Self::Terminal => "Start / end",
            Self::Input => "Input / output",
            Self::Service => "Service",
            Self::Database => "Database",
            Self::Topic => "Topic",
            Self::Note => "Sticky note",
            Self::Text => "Text",
        }
    }

    pub fn size(self) -> Vec2 {
        match self {
            Self::Decision => vec2(180., 120.),
            Self::Note => vec2(160., 140.),
            Self::Database => vec2(140., 100.),
            Self::Text => vec2(200., 60.),
            _ => vec2(160., 80.),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: Id,
    pub kind: Kind,
    pub rect: Rect,
    pub text: String,
    pub fill: Color,
    pub color: Color,
    pub font: f32,
}

impl Node {
    pub fn new(id: Id, kind: Kind, center: Pos2) -> Self {
        Self {
            id,
            kind,
            rect: Rect::from_center_size(center, kind.size()),
            text: kind.title().into(),
            fill: match kind {
                Kind::Decision | Kind::Note => GOLD,
                Kind::Input | Kind::Database => LILAC,
                Kind::Service | Kind::Process => BLUE,
                _ => TEAL,
            },
            color: INK,
            font: if kind == Kind::Text { 24. } else { 17. },
        }
    }

    pub fn text_box(&self) -> Rect {
        let r = self.rect;
        let half = r.size() * 0.5;
        let inset = match self.kind {
            Kind::Decision => half * vec2(0.38, 0.52),
            Kind::Topic => half * vec2(0.21, 0.32),
            Kind::Input => vec2((r.width() * 0.14).max(7.), 5.),
            _ => vec2(7., 5.),
        };
        let mut text = r.shrink2(inset);
        match self.kind {
            Kind::Database => text.min.y += half.y * 0.4,
            Kind::Service => text.min.y += half.y.min(10.),
            Kind::Note => text.max.y -= 9.,
            _ => {}
        }
        text
    }

    pub fn anchor(&self, towards: Pos2) -> Pos2 {
        let c = self.rect.center();
        let d = towards - c;
        let unit = d / (self.rect.size() * 0.5);
        let divisor = match self.kind {
            Kind::Decision => unit.x.abs() + unit.y.abs(),
            Kind::Topic => unit.length(),
            Kind::Input => ((unit.x + unit.y * 0.12).abs() / 0.88).max(unit.y.abs()),
            _ => unit.x.abs().max(unit.y.abs()),
        };
        if divisor < 1e-6 {
            self.rect.right_center()
        } else {
            c + d / divisor
        }
    }

    fn contains(&self, p: Pos2) -> bool {
        let c = self.rect.center();
        self.rect.contains(p) && c.distance_sq(p) <= c.distance_sq(self.anchor(p)) + 0.01
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub id: Id,
    pub from: Id,
    pub to: Id,
    pub elbow: bool,
    pub arrow: bool,
    pub caption: String,
    pub color: Color,
}

impl Link {
    pub fn route(&self, a: &Node, b: &Node) -> Vec<Pos2> {
        let (p, q) = (a.rect.center(), b.rect.center());
        if !self.elbow {
            return vec![a.anchor(q), b.anchor(p)];
        }
        let d = q - p;
        let x_gap = d.x.abs() - (a.rect.width() + b.rect.width()) * 0.5;
        let y_gap = d.y.abs() - (a.rect.height() + b.rect.height()) * 0.5;
        let (s, t) = if x_gap >= y_gap {
            let x = (a.anchor(pos2(q.x, p.y)).x + b.anchor(pos2(p.x, q.y)).x) * 0.5;
            (pos2(x, p.y), pos2(x, q.y))
        } else {
            let y = (a.anchor(pos2(p.x, q.y)).y + b.anchor(pos2(q.x, p.y)).y) * 0.5;
            (pos2(p.x, y), pos2(q.x, y))
        };
        vec![a.anchor(s), s, t, b.anchor(t)]
    }

    pub fn caption_box(&self, route: &[Pos2]) -> Rect {
        let i = route.len() / 2;
        let center = route[i - 1].lerp(route[i], 0.5);
        let width = (self.caption.chars().count() as f32 * 9. + 22.).clamp(46., 180.);
        Rect::from_center_size(center, vec2(width, 28.))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ink {
    pub id: Id,
    pub width: f32,
    pub color: Color,
    pub points: Vec<Pos2>,
}

impl Ink {
    pub fn bounds(&self) -> Rect {
        Rect::from_points(&self.points).expand(self.width * 0.5)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub version: u32,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub ink: Vec<Ink>,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            version: 1,
            nodes: Vec::new(),
            links: Vec::new(),
            ink: Vec::new(),
        }
    }
}

fn valid_position(p: Pos2) -> bool {
    p.x.abs() <= 50_000. && p.y.abs() <= 50_000.
}

fn valid_text(text: &str) -> bool {
    text.chars().all(|c| {
        matches!(c, '\n' | '\t') || (!c.is_control() && c != '\u{fffe}' && c != '\u{ffff}')
    })
}

fn near(line: &[Pos2], at: Pos2, tolerance: f32) -> bool {
    line.windows(2).any(|seg| {
        let d = seg[1] - seg[0];
        let ratio = ((at - seg[0]).dot(d) / d.length_sq().max(1e-8)).clamp(0., 1.);
        at.distance_sq(seg[0] + d * ratio) <= tolerance * tolerance
    })
}

impl Board {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1,
            "Unsupported Diagram project version {} (expected 1)",
            self.version
        );
        ensure!(
            self.nodes.len() <= 1024 && self.links.len() <= 2048 && self.ink.len() <= 2048,
            "Board limit: 1,024 shapes, 2,048 connectors and 2,048 pen strokes"
        );
        let mut ids = HashSet::new();
        for id in self.ids() {
            ensure!(
                (1..=1_000_000_000).contains(&id) && ids.insert(id),
                "Invalid or repeated object ID #{id}"
            );
        }
        let mut bytes = 0;
        for n in &self.nodes {
            ensure!(
                valid_position(n.rect.min)
                    && valid_position(n.rect.max)
                    && n.rect.width() >= MIN_SIZE.x
                    && n.rect.height() >= MIN_SIZE.y
                    && n.rect.width() <= MAX_SIZE.x
                    && n.rect.height() <= MAX_SIZE.y,
                "Invalid shape dimensions or position for #{}",
                n.id
            );
            ensure!(
                (8.0..=80.0).contains(&n.font)
                    && n.text.chars().count() <= 1024
                    && valid_text(&n.text),
                "Invalid label on shape #{} (up to 1,024 characters)",
                n.id
            );
            bytes += n.text.len();
        }
        let nodes = self.index();
        for e in &self.links {
            ensure!(
                e.from != e.to && nodes.contains_key(&e.from) && nodes.contains_key(&e.to),
                "Connector #{} must join two different shapes",
                e.id
            );
            ensure!(
                e.caption.chars().count() <= 80
                    && !e.caption.contains('\n')
                    && valid_text(&e.caption),
                "Invalid connector label #{} (up to 80 characters)",
                e.id
            );
            bytes += e.caption.len();
        }
        ensure!(bytes <= 256 * 1024, "Board text exceeds 256 KiB");
        let mut points = 0;
        for s in &self.ink {
            points += s.points.len();
            ensure!(points <= MAX_POINTS, "Board limit: 100,000 pen points");
            ensure!(
                (1.0..=32.0).contains(&s.width)
                    && s.points.len() >= 2
                    && s.points.iter().copied().all(valid_position),
                "Invalid pen stroke #{}",
                s.id
            );
        }
        Ok(())
    }

    pub fn ids(&self) -> impl Iterator<Item = Id> + '_ {
        self.nodes
            .iter()
            .map(|n| n.id)
            .chain(self.links.iter().map(|e| e.id))
            .chain(self.ink.iter().map(|s| s.id))
    }

    pub fn next_id(&self) -> Id {
        self.ids().max().unwrap_or(0) + 1
    }

    pub fn index(&self) -> HashMap<Id, &Node> {
        self.nodes.iter().map(|n| (n.id, n)).collect()
    }

    pub fn bounds(&self) -> Rect {
        let mut bounds = Rect::NOTHING;
        for n in &self.nodes {
            bounds = bounds.union(n.rect);
        }
        for s in &self.ink {
            bounds = bounds.union(s.bounds());
        }
        let nodes = self.index();
        for e in self.links.iter().filter(|e| !e.caption.is_empty()) {
            let points = e.route(nodes[&e.from], nodes[&e.to]);
            bounds = bounds.union(e.caption_box(&points));
        }
        bounds
    }

    pub fn shape_at(&self, p: Pos2) -> Option<Id> {
        self.nodes
            .iter()
            .rev()
            .find(|n| n.contains(p))
            .map(|n| n.id)
    }

    pub fn hit(&self, p: Pos2, tolerance: f32) -> Option<Id> {
        for s in self.ink.iter().rev() {
            if near(&s.points, p, tolerance + s.width * 0.5) {
                return Some(s.id);
            }
        }
        if let Some(id) = self.shape_at(p) {
            return Some(id);
        }
        let nodes = self.index();
        self.links.iter().rev().find_map(|e| {
            let path = e.route(nodes[&e.from], nodes[&e.to]);
            (near(&path, p, tolerance)
                || (!e.caption.is_empty() && e.caption_box(&path).contains(p)))
            .then_some(e.id)
        })
    }

    pub fn enclosed(&self, r: Rect) -> Selection {
        self.nodes
            .iter()
            .filter(|n| r.contains_rect(n.rect))
            .map(|n| n.id)
            .chain(
                self.ink
                    .iter()
                    .filter(|s| r.contains_rect(s.bounds()))
                    .map(|s| s.id),
            )
            .collect()
    }

    pub fn translate(&mut self, selected: &Selection, by: Vec2) {
        for n in &mut self.nodes {
            if selected.contains(&n.id) {
                n.rect = n.rect.translate(by);
            }
        }
        for s in &mut self.ink {
            if selected.contains(&s.id) {
                for p in &mut s.points {
                    *p += by;
                }
            }
        }
    }

    pub fn remove(&mut self, selected: &Selection) {
        self.nodes.retain(|n| !selected.contains(&n.id));
        self.ink.retain(|s| !selected.contains(&s.id));
        self.links
            .retain(|e| ![e.id, e.from, e.to].iter().any(|i| selected.contains(i)));
    }

    pub fn fragment(&self, selected: &Selection) -> Self {
        Self {
            version: self.version,
            nodes: self
                .nodes
                .iter()
                .filter(|n| selected.contains(&n.id))
                .cloned()
                .collect(),
            ink: self
                .ink
                .iter()
                .filter(|s| selected.contains(&s.id))
                .cloned()
                .collect(),
            links: self
                .links
                .iter()
                .filter(|e| selected.contains(&e.from) && selected.contains(&e.to))
                .cloned()
                .collect(),
        }
    }

    pub fn insert(&mut self, mut fragment: Self, offset: Vec2) -> Selection {
        let ids: HashMap<_, _> = fragment.ids().zip(self.next_id()..).collect();
        for node in &mut fragment.nodes {
            node.id = ids[&node.id];
        }
        for line in &mut fragment.ink {
            line.id = ids[&line.id];
        }
        for edge in &mut fragment.links {
            edge.id = ids[&edge.id];
            edge.from = ids[&edge.from];
            edge.to = ids[&edge.to];
        }
        let selected = ids.values().copied().collect();
        fragment.translate(&selected, offset);
        self.nodes.extend(fragment.nodes);
        self.ink.extend(fragment.ink);
        self.links.extend(fragment.links);
        selected
    }
}
