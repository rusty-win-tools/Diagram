use crate::{
    board::{Board, Color, Id, Ink, Kind, MAX_POINTS, MAX_SIZE, MIN_SIZE, Selection},
    drawing::{self, Screen, Surface, View},
    editor::Editor,
};
use anyhow::Result;
use pulse_ui::egui::{self as egui, *};

const GRID: f32 = 20.;
const SELECT: Color32 = Color32::from_rgb(12, 92, 211);
pub const MIN_ZOOM: f32 = 0.001;

#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Select,
    Place(Kind),
    Link,
    Pen,
    Pan,
}

enum Gesture {
    Move {
        start: Pos2,
        saved: Board,
        id: Id,
    },
    Resize {
        start: Pos2,
        saved: Board,
        id: Id,
    },
    Box {
        start: Pos2,
        end: Pos2,
        base: Selection,
    },
    Pan {
        screen: Pos2,
        center: Pos2,
    },
    Pen(Ink),
    Connect(Id),
}

pub struct Canvas {
    pub editor: Editor,
    pub tool: Tool,
    pub pen: Color,
    pub width: f32,
    pub arrow: bool,
    pub elbow: bool,
    pub grid: bool,
    pub snap: bool,
    pub zoom: f32,
    pub fit_pending: bool,
    pub focus_text: bool,
    pub inspector: bool,
    center: Pos2,
    pending: Option<Id>,
    gesture: Option<Gesture>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            editor: Editor::default(),
            tool: Tool::Select,
            pen: [26, 82, 158],
            width: 3.,
            arrow: true,
            elbow: false,
            grid: true,
            snap: true,
            zoom: 1.,
            fit_pending: false,
            focus_text: false,
            inspector: true,
            center: Pos2::ZERO,
            pending: None,
            gesture: None,
        }
    }
}

fn snap(p: Pos2) -> Pos2 {
    pos2((p.x / GRID).round() * GRID, (p.y / GRID).round() * GRID)
}

impl Canvas {
    pub fn busy(&self) -> bool {
        self.gesture.is_some()
    }

    pub fn set_tool(&mut self, tool: Tool) {
        match self.gesture.take() {
            Some(Gesture::Move { saved, .. } | Gesture::Resize { saved, .. }) => {
                self.editor.board = saved
            }
            Some(Gesture::Box { base, .. }) => self.editor.selected = base,
            _ => {}
        }
        self.pending = None;
        self.tool = tool;
        self.editor.finish_group();
    }

    pub fn hint(&self) -> &'static str {
        match self.tool {
            Tool::Select => "Drag to move or box-select   •   Shift adds   •   Wheel zooms",
            Tool::Place(_) => "Click to place a shape   •   Esc cancels",
            Tool::Pan => "Drag the canvas   •   Wheel zooms",
            Tool::Pen => "Drag to draw   •   Esc to select",
            Tool::Link if self.pending.is_some() => {
                "Choose the destination shape   •   Esc cancels"
            }
            Tool::Link => "Click two shapes or drag from source to destination",
        }
    }

    pub fn view(&self, rect: Rect) -> View {
        View {
            origin: rect.center() - self.center.to_vec2() * self.zoom,
            zoom: self.zoom,
        }
    }

    pub fn fit(&mut self, rect: Rect) {
        let bounds = self.editor.board.bounds();
        self.fit_pending = false;
        if !bounds.is_positive() {
            self.zoom = 1.;
            self.center = Pos2::ZERO;
            return;
        }
        let available = (rect.size() - Vec2::splat(64.)).max(Vec2::splat(100.));
        self.zoom = (available / bounds.size()).min_elem().clamp(MIN_ZOOM, 2.);
        self.center = bounds.center();
    }

    pub fn zoom_at(&mut self, rect: Rect, mouse: Pos2, factor: f32) {
        let fixed = self.view(rect).world(mouse);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, 5.);
        self.center = fixed - (mouse - rect.center()) / self.zoom;
    }

    fn handle(&self) -> Option<(Id, Pos2)> {
        let id = self.editor.only()?;
        self.editor
            .board
            .nodes
            .iter()
            .find(|n| n.id == id)
            .map(|n| (id, n.rect.max))
    }

    fn start(&mut self, world: Pos2, screen: Pos2, pan: bool, extend: bool) -> Result<()> {
        self.editor.finish_group();
        if pan || self.tool == Tool::Pan {
            self.gesture = Some(Gesture::Pan {
                screen,
                center: self.center,
            });
            return Ok(());
        }
        match self.tool {
            Tool::Place(kind) => {
                self.editor
                    .add(kind, if self.snap { snap(world) } else { world })?;
                self.set_tool(Tool::Select);
                self.inspector = true;
                self.focus_text = true;
            }
            Tool::Link => {
                if let Some(id) = self.editor.board.shape_at(world) {
                    let source = self.pending.unwrap_or(id);
                    self.pending = Some(source);
                    self.gesture = Some(Gesture::Connect(source));
                    self.editor.select(source);
                } else {
                    self.pending = None;
                }
            }
            Tool::Pen => {
                self.gesture = Some(Gesture::Pen(Ink {
                    id: self.editor.board.next_id(),
                    points: vec![world],
                    width: self.width,
                    color: self.pen,
                }));
            }
            Tool::Select => {
                if let Some((id, at)) = self.handle()
                    && at.distance(world) * self.zoom <= 11.
                {
                    self.gesture = Some(Gesture::Resize {
                        start: world,
                        saved: self.editor.board.clone(),
                        id,
                    });
                } else if let Some(id) = self.editor.board.hit(world, 6. / self.zoom) {
                    if extend && !self.editor.selected.insert(id) {
                        self.editor.selected.remove(&id);
                    } else {
                        if !self.editor.selected.contains(&id) {
                            self.editor.select(id);
                        }
                        self.gesture = Some(Gesture::Move {
                            start: world,
                            saved: self.editor.board.clone(),
                            id,
                        });
                    }
                } else {
                    if !extend {
                        self.editor.selected.clear();
                    }
                    self.gesture = Some(Gesture::Box {
                        start: world,
                        end: world,
                        base: self.editor.selected.clone(),
                    });
                }
            }
            Tool::Pan => unreachable!(),
        }
        Ok(())
    }

    fn drag(&mut self, world: Pos2, mouse: Pos2) {
        let Some(gesture) = &mut self.gesture else {
            return;
        };
        match gesture {
            Gesture::Move { start, saved, id } => {
                let mut delta = world - *start;
                if delta.length() * self.zoom < 2. {
                    delta = Vec2::ZERO;
                } else if self.snap
                    && let Some(node) = saved.nodes.iter().find(|n| n.id == *id)
                {
                    delta = snap(node.rect.min + delta) - node.rect.min;
                }
                self.editor.board.clone_from(saved);
                self.editor.board.translate(&self.editor.selected, delta);
            }
            Gesture::Resize { start, saved, id } => {
                if let Some(index) = saved.nodes.iter().position(|n| n.id == *id) {
                    let original = saved.nodes[index].rect;
                    let mut max = original.max + (world - *start);
                    if self.snap && world != *start {
                        max = snap(max);
                    }
                    let size = (max - original.min).clamp(MIN_SIZE, MAX_SIZE);
                    self.editor.board.nodes[index].rect = Rect::from_min_size(original.min, size);
                }
            }
            Gesture::Pan { screen, center } => {
                self.center = *center - (mouse - *screen) / self.zoom
            }
            Gesture::Pen(line) => {
                if line.points.len() <= MAX_POINTS
                    && line.points.last().unwrap().distance(world) * self.zoom >= 1.5
                {
                    line.points.push(world);
                }
            }
            Gesture::Box { start, end, base } => {
                *end = world;
                self.editor.selected.clone_from(base);
                self.editor
                    .selected
                    .extend(self.editor.board.enclosed(Rect::from_two_pos(*start, *end)));
            }
            Gesture::Connect(_) => {}
        }
    }

    fn release(&mut self, world: Pos2) -> Result<()> {
        match self.gesture.take() {
            Some(Gesture::Move { saved, .. } | Gesture::Resize { saved, .. }) => {
                self.editor.commit(saved, None)?
            }
            Some(Gesture::Pen(mut ink)) => {
                if ink.points.len() == 1 {
                    ink.points.push(ink.points[0] + vec2(0.1, 0.));
                }
                self.editor.draw(ink)?;
            }
            Some(Gesture::Connect(from)) => {
                if let Some(to) = self.editor.board.shape_at(world)
                    && from != to
                {
                    self.pending = None;
                    self.editor.connect(from, to, self.elbow, self.arrow)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn background(&self, painter: &Painter, frame: Rect, view: View) {
        painter.rect_filled(frame, 6, Color32::WHITE);
        if self.grid {
            let mut step = GRID * self.zoom;
            while step < 10. {
                step *= 5.;
            }
            let line = Stroke::new(1_f32, Color32::from_rgb(232, 238, 245));
            let mut x = frame.left() + (view.origin.x - frame.left()).rem_euclid(step);
            while x < frame.right() {
                painter.vline(x, frame.y_range(), line);
                x += step;
            }
            let mut y = frame.top() + (view.origin.y - frame.top()).rem_euclid(step);
            while y < frame.bottom() {
                painter.hline(frame.x_range(), y, line);
                y += step;
            }
        }
        if self.editor.board.ids().next().is_none() && !self.busy() && self.tool == Tool::Select {
            painter.text(
                frame.center() - vec2(0., 16.),
                Align2::CENTER_CENTER,
                "Create your first shape",
                pulse_ui::bold(19.),
                drawing::rgb(crate::board::INK),
            );
            painter.text(
                frame.center() + vec2(0., 16.),
                Align2::CENTER_CENTER,
                "Choose Add, Pen or Templates",
                FontId::proportional(15.),
                Color32::from_rgb(78, 99, 120),
            );
        }
    }

    fn overlay(&self, screen: &mut Screen<'_>, cursor: Option<Pos2>) {
        let view = screen.view;
        let painter = screen.painter;
        let outline = Stroke::new(1.6_f32, SELECT);
        let highlight = |r: Rect| {
            painter.rect_stroke(view.rect(r).expand(4.), 4, outline, StrokeKind::Outside);
        };
        for n in &self.editor.board.nodes {
            if self.editor.selected.contains(&n.id) {
                highlight(n.rect);
            }
        }
        for line in &self.editor.board.ink {
            if self.editor.selected.contains(&line.id) {
                highlight(line.bounds());
            }
        }
        let nodes = self.editor.board.index();
        for e in self
            .editor
            .board
            .links
            .iter()
            .filter(|e| self.editor.selected.contains(&e.id))
        {
            let path = e.route(nodes[&e.from], nodes[&e.to]);
            for point in path {
                painter.circle_filled(view.screen(point), 4., SELECT);
            }
        }
        if self.tool == Tool::Select
            && let Some((_, at)) = self.handle()
        {
            painter.rect_filled(
                Rect::from_center_size(view.screen(at), Vec2::splat(12.)),
                3,
                SELECT,
            );
        }
        if let (Some(id), Some(mouse)) = (self.pending, cursor)
            && let Some(n) = nodes.get(&id)
        {
            painter.line_segment([view.screen(n.anchor(view.world(mouse))), mouse], outline);
        }
        match &self.gesture {
            Some(Gesture::Box { start, end, .. }) => {
                let r = view.rect(Rect::from_two_pos(*start, *end));
                painter.rect_filled(r, 0, SELECT.gamma_multiply(0.09));
                painter.rect_stroke(r, 0, outline, StrokeKind::Inside);
            }
            Some(Gesture::Pen(ink)) => screen.path(&ink.points, None, ink.color, ink.width),
            _ => {}
        }
    }

    pub fn show(&mut self, ui: &mut Ui) -> Result<()> {
        let size = ui.available_size().max(Vec2::splat(80.));
        let (response, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let frame = response.rect;
        if self.fit_pending {
            self.fit(frame);
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if response.hovered()
            && let Some(mouse) = pointer
        {
            if !self.busy() {
                let factor = ui.input(|i| {
                    if i.raw_scroll_delta.y != 0. {
                        (i.raw_scroll_delta.y * 0.003).clamp(-1., 1.).exp()
                    } else {
                        i.zoom_delta()
                    }
                });
                if factor != 1. {
                    self.zoom_at(frame, mouse, factor);
                }
            }
            let icon = match self.tool {
                Tool::Pan => egui::CursorIcon::Grab,
                Tool::Select
                    if self.handle().is_some_and(|(_, point)| {
                        self.view(frame).screen(point).distance(mouse) < 11.
                    }) =>
                {
                    CursorIcon::ResizeNwSe
                }
                Tool::Select => CursorIcon::Default,
                _ => CursorIcon::Crosshair,
            };
            ui.ctx().set_cursor_icon(icon);
        }
        if !self.busy()
            && response.contains_pointer()
            && ui.is_enabled()
            && ui.input(|i| i.pointer.any_pressed())
            && let Some(mouse) = ui.input(|i| i.pointer.press_origin()).or(pointer)
        {
            let (pan, extend) = ui.input(|i| {
                (
                    i.pointer.secondary_down() || i.pointer.middle_down() || i.key_down(Key::Space),
                    i.modifiers.shift,
                )
            });
            self.start(self.view(frame).world(mouse), mouse, pan, extend)?;
        }
        if self.busy() {
            let mouse = pointer.unwrap_or(frame.center());
            let world = self.view(frame).world(mouse);
            if pointer.is_some() {
                self.drag(world, mouse);
            }
            if ui.input(|i| !i.pointer.any_down()) {
                self.release(world)?;
            }
        }
        if response.double_clicked() && self.tool == Tool::Select && self.editor.only().is_some() {
            self.inspector = true;
            self.focus_text = true;
        }
        let mut screen = Screen {
            painter: &painter,
            view: self.view(frame),
        };
        self.background(&painter, frame, screen.view);
        drawing::paint(&self.editor.board, &mut screen);
        self.overlay(&mut screen, pointer);
        Ok(())
    }
}
