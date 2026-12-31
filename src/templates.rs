use crate::board::{BLUE, Board, Color, GOLD, INK, Id, Kind, LILAC, Link, Node, PINK, TEAL};
use emath::{Rect, pos2, vec2};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Copy, PartialEq)]
pub enum Template {
    Blank,
    Flow,
    System,
    Mind,
    Board,
}

impl Template {
    pub const ALL: [Self; 5] = [
        Self::Blank,
        Self::Flow,
        Self::System,
        Self::Mind,
        Self::Board,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Blank => "Blank canvas",
            Self::Flow => "Approval flow",
            Self::System => "Web architecture",
            Self::Mind => "Mind map",
            Self::Board => "Team whiteboard",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Blank => "Start from scratch with shapes, ink and text.",
            Self::Flow => "A decision, two paths and a shared outcome.",
            Self::System => "Service boundaries, storage and a message queue.",
            Self::Mind => "Branch out from a central concept.",
            Self::Board => "Move sticky notes from idea to action.",
        }
    }

    pub fn make(self) -> Board {
        use Kind::*;
        let mut board = Board::default();
        let mut node = |kind, x, y, fill: Color, text: &str| {
            let id = board.next_id();
            let mut n = Node::new(id, kind, pos2(x, y));
            n.fill = fill;
            n.text = text.into();
            board.nodes.push(n);
        };
        match self {
            Self::Blank => {}
            Self::Flow => {
                node(Terminal, 0., -250., TEAL, "Request");
                node(Process, 0., -120., BLUE, "Review");
                node(Decision, 0., 40., GOLD, "Approved?");
                node(Process, -180., 220., TEAL, "Publish");
                node(Process, 180., 220., PINK, "Return feedback");
                node(Terminal, 0., 360., LILAC, "Notify author");
            }
            Self::System => {
                node(Input, -370., 0., LILAC, "Browser");
                node(Service, -130., 0., BLUE, "API gateway");
                node(Service, 130., -110., TEAL, "Catalog service");
                node(Service, 130., 110., TEAL, "Order service");
                node(Database, 390., -110., GOLD, "Products");
                node(Process, 390., 110., PINK, "Event queue");
                node(Service, 390., 270., BLUE, "Worker");
            }
            Self::Mind => {
                node(Topic, 0., 0., TEAL, "New project");
                node(Topic, -250., -100., BLUE, "People");
                node(Topic, 250., -100., GOLD, "Goals");
                node(Topic, -250., 100., PINK, "Risks");
                node(Topic, 250., 100., LILAC, "Resources");
                node(Process, -410., -250., BLUE, "Partners");
                node(Process, -180., -250., BLUE, "Team");
                node(Process, 410., 250., LILAC, "Budget");
            }
            Self::Board => {
                for (x, title, color, first, second) in [
                    (
                        -240.,
                        "Explore",
                        GOLD,
                        "Talk to users",
                        "Sketch three ideas",
                    ),
                    (0., "Try", BLUE, "Build prototype", "Test the journey"),
                    (240., "Done", TEAL, "Agree on goals", "Set a time box"),
                ] {
                    node(Text, x, -155., color, title);
                    node(Note, x, -30., color, first);
                    node(Note, x, 145., color, second);
                }
            }
        }
        let pairs: &[(Id, Id, &str)] = match self {
            Self::Flow => &[
                (1, 2, ""),
                (2, 3, ""),
                (3, 4, "Yes"),
                (3, 5, "No"),
                (4, 6, ""),
                (5, 6, ""),
            ],
            Self::System => &[
                (1, 2, "HTTPS"),
                (2, 3, ""),
                (2, 4, ""),
                (3, 5, ""),
                (4, 6, ""),
                (6, 7, ""),
            ],
            Self::Mind => &[
                (1, 2, ""),
                (1, 3, ""),
                (1, 4, ""),
                (1, 5, ""),
                (2, 6, ""),
                (2, 7, ""),
                (5, 8, ""),
            ],
            _ => &[],
        };
        for &(from, to, label) in pairs {
            board.links.push(Link {
                id: board.next_id(),
                from,
                to,
                elbow: self == Self::System,
                arrow: self != Self::Mind,
                caption: label.into(),
                color: INK,
            });
        }
        board
    }
}

#[derive(Clone, Copy)]
pub enum Layout {
    Grid,
    Down,
    Across,
}

// Seed disconnected cycles in document order once the rooted components are complete.
fn layers(board: &Board) -> HashMap<Id, usize> {
    let incoming: HashSet<_> = board.links.iter().map(|e| e.to).collect();
    let mut queue: VecDeque<_> = board
        .nodes
        .iter()
        .filter(|n| !incoming.contains(&n.id))
        .map(|n| (n.id, 0usize))
        .collect();
    let mut depth = HashMap::new();
    loop {
        while let Some((id, level)) = queue.pop_front() {
            if depth.contains_key(&id) {
                continue;
            }
            depth.insert(id, level);
            for e in board.links.iter().filter(|e| e.from == id) {
                queue.push_back((e.to, level + 1));
            }
        }
        let Some(root) = board.nodes.iter().find(|n| !depth.contains_key(&n.id)) else {
            break;
        };
        queue.push_back((root.id, 0));
    }
    depth
}

pub fn arrange(board: &mut Board, layout: Layout) {
    if board.nodes.is_empty() {
        return;
    }
    let columns = (board.nodes.len() as f32).sqrt().ceil() as usize;
    let depths = layers(board);
    let mut rows = Vec::<Vec<usize>>::new();
    let mut spacing = vec2(0., 0.);
    for (i, node) in board.nodes.iter().enumerate() {
        spacing = spacing.max(node.rect.size());
        let row = if matches!(layout, Layout::Grid) {
            i / columns
        } else {
            depths[&node.id]
        };
        if row >= rows.len() {
            rows.resize_with(row + 1, Vec::new);
        }
        rows[row].push(i);
    }
    spacing += vec2(80., 80.);
    for (level, ids) in rows.iter().enumerate() {
        for (i, &index) in ids.iter().enumerate() {
            let across = i as f32 - (ids.len() - 1) as f32 * 0.5;
            let along = level as f32 - (rows.len() - 1) as f32 * 0.5;
            let offset = match layout {
                Layout::Across => vec2(along, across),
                _ => vec2(across, along),
            };
            let n = &mut board.nodes[index];
            n.rect = Rect::from_center_size((spacing * offset).to_pos2(), n.rect.size());
        }
    }
}
