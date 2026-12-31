use crate::{
    board::{BLUE, Color, GOLD, INK, Kind, LILAC, MAX_SIZE, MIN_SIZE, Node, PINK, TEAL},
    canvas::{Canvas, MIN_ZOOM, Tool},
    drawing::rgb,
    editor::Group,
    templates::{self, Layout as Arrange},
};
use anyhow::Result;
use pulse_ui::{self as p, Palette, egui::*};

fn swatches(ui: &mut Ui, label: &str, color: &mut Color) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.color_edit_button_srgb(color);
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        for c in [TEAL, BLUE, LILAC, PINK, GOLD, [255; 3], INK] {
            let border = if *color == c {
                ui.visuals().selection.stroke
            } else {
                Stroke::NONE
            };
            let name = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
            let (r, response) = ui.allocate_exact_size(vec2(23., 23.), Sense::click());
            ui.painter().rect_filled(r, 5, rgb(c));
            ui.painter().rect_stroke(r, 5, border, StrokeKind::Outside);
            if response.on_hover_text(name).clicked() {
                *color = c;
            }
        }
    });
}

fn text_field(ui: &mut Ui, text: &mut String, is_node: bool, focus: bool) -> bool {
    let edit = if is_node {
        TextEdit::multiline(text).desired_rows(3).char_limit(1024)
    } else {
        TextEdit::singleline(text)
            .hint_text("Connector label")
            .char_limit(80)
    };
    let mut output = edit.desired_width(f32::INFINITY).show(ui);
    if focus {
        output.response.request_focus();
        output
            .state
            .cursor
            .set_char_range(Some(text::CCursorRange::two(
                output.galley.begin(),
                output.galley.end(),
            )));
        output.state.store(ui.ctx(), output.response.id);
    }
    output.response.changed()
}

fn style(ui: &mut Ui, n: &mut Node) {
    ComboBox::from_id_salt("kind")
        .selected_text(n.kind.title())
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for kind in Kind::ALL {
                ui.selectable_value(&mut n.kind, kind, kind.title());
            }
        });
    ui.horizontal(|ui| {
        ui.label("Font");
        ui.add(DragValue::new(&mut n.font).range(8.0..=80.0).suffix(" px"));
    });
    ui.horizontal(|ui| {
        let mut size = n.rect.size();
        ui.add(
            DragValue::new(&mut size.x)
                .range(MIN_SIZE.x..=MAX_SIZE.x)
                .prefix("W "),
        );
        ui.add(
            DragValue::new(&mut size.y)
                .range(MIN_SIZE.y..=MAX_SIZE.y)
                .prefix("H "),
        );
        if size != n.rect.size() {
            n.rect = Rect::from_min_size(n.rect.min, size);
        }
    });
    if n.kind != Kind::Text {
        swatches(ui, "Fill", &mut n.fill);
    }
    swatches(ui, "Text & outline", &mut n.color);
}

impl Canvas {
    pub fn tools(&mut self, ui: &mut Ui) -> Result<()> {
        let mut result = Ok(());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding = vec2(8., 4.);
            ui.menu_button("+ Add", |ui| {
                for kind in Kind::ALL {
                    if ui.button(kind.title()).clicked() {
                        self.set_tool(Tool::Place(kind));
                        ui.close();
                    }
                }
            });
            for (name, tool) in [
                ("Select", Tool::Select),
                ("Connect", Tool::Link),
                ("Pen", Tool::Pen),
                ("Pan", Tool::Pan),
            ] {
                if ui.selectable_label(self.tool == tool, name).clicked() {
                    self.set_tool(tool);
                }
            }
            ui.menu_button("Arrange", |ui| {
                for (title, mode) in [
                    ("Grid", Arrange::Grid),
                    ("Flow down", Arrange::Down),
                    ("Flow across", Arrange::Across),
                ] {
                    if ui.button(title).clicked() {
                        self.set_tool(Tool::Select);
                        match self
                            .editor
                            .change(None, |board| templates::arrange(board, mode))
                        {
                            Ok(()) => self.fit_pending = true,
                            Err(e) => result = Err(e),
                        }
                        ui.close();
                    }
                }
            });
            if ui.selectable_label(self.inspector, "Details").clicked() {
                self.inspector = !self.inspector;
            }
        });
        result
    }

    pub fn view_bar(&mut self, ui: &mut Ui, t: Palette) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding = vec2(8., 4.);
            if ui.button("−").clicked() {
                self.zoom = (self.zoom / 1.25).max(MIN_ZOOM);
            }
            let precision = usize::from(self.zoom < 0.01);
            if ui
                .button(format!("{:.precision$}%", self.zoom * 100.))
                .on_hover_text("Reset to 100%")
                .clicked()
            {
                self.zoom = 1.;
            }
            if ui.button("+").clicked() {
                self.zoom = (self.zoom * 1.25).min(5.);
            }
            if ui.button("Fit").clicked() {
                self.fit_pending = true;
            }
            ui.checkbox(&mut self.grid, "Grid");
            ui.checkbox(&mut self.snap, "Snap");
            if let Tool::Place(kind) = self.tool {
                p::badge(ui, t, kind.title());
            }
        });
    }

    pub fn inspect(&mut self, ui: &mut Ui, t: Palette) -> Result<()> {
        ui.spacing_mut().item_spacing.y = 7.;
        ui.spacing_mut().button_padding.x = 8.;
        if self.tool == Tool::Pen {
            ui.label(p::section("Pen"));
            swatches(ui, "Color", &mut self.pen);
            ui.add(Slider::new(&mut self.width, 1.0..=32.0).suffix(" px"));
            ui.label(p::small(
                t,
                "Select a stroke to recolor, move or delete it.",
            ));
        } else if self.tool == Tool::Link {
            ui.label(p::section("Connector"));
            ui.checkbox(&mut self.arrow, "Arrowhead");
            ui.checkbox(&mut self.elbow, "Right angles");
            ui.label(p::small(
                t,
                "Switch to Select to edit an existing line or add a label.",
            ));
        } else if self.editor.selected.is_empty() {
            ui.label(p::section("Shape library"));
            ui.label(p::small(t, "Pick a shape, then click the board."));
            for kind in Kind::ALL {
                if ui
                    .selectable_label(self.tool == Tool::Place(kind), kind.title())
                    .clicked()
                {
                    self.set_tool(Tool::Place(kind));
                }
            }
        } else {
            ui.label(p::section("Selection"));
            if let Some(id) = self.editor.only() {
                ui.push_id(id, |ui| self.object(ui, t, id)).inner?;
            } else {
                ui.label(format!("{} objects", self.editor.selected.len()));
                ui.label(p::small(t, "Move together by dragging one selected shape. Copy includes all connections inside the group."));
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| -> Result<()> {
                if ui.button("Copy").clicked() {
                    self.editor.copy()?;
                }
                if ui.button("Duplicate").clicked() {
                    self.editor.copy()?;
                    self.editor.paste()?;
                }
                if ui.button("Delete").clicked() {
                    self.editor.delete()?;
                }
                Ok(())
            })
            .inner?;
        }
        if ui
            .add_enabled(self.editor.can_paste(), Button::new("Paste copy"))
            .clicked()
        {
            self.set_tool(Tool::Select);
            self.editor.paste()?;
        }
        Ok(())
    }

    fn object(&mut self, ui: &mut Ui, t: Palette, id: crate::board::Id) -> Result<()> {
        let focus = std::mem::take(&mut self.focus_text);
        let edit = &mut self.editor;
        if let Some(index) = edit.board.nodes.iter().position(|n| n.id == id) {
            let mut n = edit.board.nodes[index].clone();
            let text = text_field(ui, &mut n.text, true, focus);
            style(ui, &mut n);
            if edit.board.nodes[index] != n {
                let group = if text {
                    Group::Label(id)
                } else {
                    Group::Style(id)
                };
                edit.change(Some(group), |board| board.nodes[index] = n)?;
            }
            ui.horizontal(|ui| -> Result<()> {
                if ui.button("To front").clicked() {
                    edit.change(None, |b| {
                        let n = b.nodes.remove(index);
                        b.nodes.push(n);
                    })?;
                }
                if ui.button("To back").clicked() {
                    edit.change(None, |b| {
                        let n = b.nodes.remove(index);
                        b.nodes.insert(0, n);
                    })?;
                }
                Ok(())
            })
            .inner?;
            ui.label(p::small(t, "Text fits the box. Enlarge it if you see …"));
        } else if let Some(index) = edit.board.links.iter().position(|e| e.id == id) {
            let mut line = edit.board.links[index].clone();
            let text = text_field(ui, &mut line.caption, false, focus);
            ui.checkbox(&mut line.elbow, "Right angles");
            ui.checkbox(&mut line.arrow, "Arrowhead");
            if ui.button("Reverse").clicked() {
                std::mem::swap(&mut line.from, &mut line.to);
            }
            swatches(ui, "Line & label", &mut line.color);
            if line != edit.board.links[index] {
                let group = if text {
                    Group::Label(id)
                } else {
                    Group::Style(id)
                };
                edit.change(Some(group), |b| b.links[index] = line)?;
            }
        } else if let Some(index) = edit.board.ink.iter().position(|s| s.id == id) {
            let stroke = &edit.board.ink[index];
            let (mut width, mut color) = (stroke.width, stroke.color);
            swatches(ui, "Stroke", &mut color);
            ui.add(Slider::new(&mut width, 1.0..=32.0).suffix(" px"));
            if stroke.width != width || stroke.color != color {
                edit.change(Some(Group::Style(id)), |b| {
                    b.ink[index].width = width;
                    b.ink[index].color = color;
                })?;
            }
        }
        Ok(())
    }

    pub fn shortcuts(&mut self, ctx: &Context) -> Result<()> {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.set_tool(Tool::Select);
            return Ok(());
        }
        if self.busy() {
            return Ok(());
        }
        let ctrl = |key| ctx.input(|i| i.modifiers.ctrl && i.key_pressed(key));
        let pressed = |key| ctx.input(|i| !i.modifiers.ctrl && i.key_pressed(key));
        if ctrl(Key::Z) || ctrl(Key::Y) {
            self.set_tool(Tool::Select);
            if ctrl(Key::Y) || ctx.input(|i| i.modifiers.shift) {
                self.editor.redo();
            } else {
                self.editor.undo();
            }
        } else if ctrl(Key::A) {
            self.set_tool(Tool::Select);
            self.editor.selected = self.editor.board.ids().collect();
        } else if ctrl(Key::C) || ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy))) {
            self.editor.copy()?;
        } else if ctrl(Key::V)
            || ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Paste(_))))
        {
            self.set_tool(Tool::Select);
            self.editor.paste()?;
        } else if ctrl(Key::D) {
            self.set_tool(Tool::Select);
            self.editor.copy()?;
            self.editor.paste()?;
        } else if pressed(Key::Delete) || pressed(Key::Backspace) {
            self.set_tool(Tool::Select);
            self.editor.delete()?;
        } else if pressed(Key::F) {
            self.fit_pending = true;
        } else if pressed(Key::V) {
            self.set_tool(Tool::Select);
        } else if pressed(Key::P) {
            self.set_tool(Tool::Pen);
        } else if pressed(Key::C) {
            self.set_tool(Tool::Link);
        } else if !self.editor.selected.is_empty() {
            for (key, by) in [
                (Key::ArrowLeft, -Vec2::X),
                (Key::ArrowRight, Vec2::X),
                (Key::ArrowUp, -Vec2::Y),
                (Key::ArrowDown, Vec2::Y),
            ] {
                if pressed(key) {
                    let step = if ctx.input(|i| i.modifiers.shift) {
                        20.
                    } else {
                        1.
                    };
                    let selection = self.editor.selected.clone();
                    self.editor
                        .change(None, |b| b.translate(&selection, by * step))?;
                }
            }
        }
        Ok(())
    }
}
