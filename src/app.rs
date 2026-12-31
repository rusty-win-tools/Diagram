use crate::{
    board::Board,
    canvas::{Canvas, Tool},
    drawing::{self, Screen, View},
    files::{self, Format},
    templates::Template,
};
use anyhow::{Context as _, Result, anyhow};
use pulse_ui::{self as p, Latest, Shell, eframe, egui::*};
use std::{path::PathBuf, sync::Arc};

enum Request {
    New(Template),
    Open(PathBuf),
    Close,
}

enum Done {
    Loaded(PathBuf, Board),
    Saved(PathBuf, Format),
}

pub struct Diagram {
    shell: Shell,
    tab: usize,
    canvas: Canvas,
    path: Option<PathBuf>,
    saved: Board,
    png_scale: u32,
    worker: Option<Arc<Latest<Result<Done>>>>,
    confirm: Option<Request>,
    closing: bool,
    error: Option<String>,
}

impl Diagram {
    pub fn new(shell: Shell) -> Self {
        Self {
            shell,
            tab: 0,
            canvas: Canvas::default(),
            path: None,
            saved: Board::default(),
            png_scale: 2,
            worker: None,
            confirm: None,
            closing: false,
            error: None,
        }
    }

    fn dirty(&self) -> bool {
        self.saved != self.canvas.editor.board
    }

    fn blocked(&self) -> bool {
        self.worker.is_some() || self.confirm.is_some() || self.error.is_some() || self.closing
    }

    fn report(&mut self, result: Result<()>) {
        if let Err(e) = result {
            self.error = Some(format!("{e:#}"));
        }
    }

    fn run(&mut self, ctx: &Context, job: impl FnOnce() -> Result<Done> + Send + 'static) {
        if self.worker.is_some() {
            return;
        }
        self.canvas.editor.finish_group();
        let output = Latest::new(ctx);
        let sender = output.clone();
        match std::thread::Builder::new()
            .name("Diagram file".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
                    .unwrap_or_else(|_| Err(anyhow!("File processing stopped unexpectedly.")));
                sender.post(result);
            }) {
            Ok(_) => self.worker = Some(output),
            Err(e) => self.error = Some(format!("Cannot start file worker: {e}")),
        }
    }

    fn poll(&mut self) {
        let Some(result) = self.worker.as_ref().and_then(|task| task.take()) else {
            return;
        };
        self.worker = None;
        match result {
            Ok(Done::Loaded(path, board)) => {
                self.saved = board.clone();
                self.replace(Some(path), board);
            }
            Ok(Done::Saved(path, format)) => {
                self.shell.notice(format!("Saved {}", path.display()));
                if format == Format::Project {
                    self.path = Some(path);
                    self.saved = self.canvas.editor.board.clone();
                }
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    fn replace(&mut self, path: Option<PathBuf>, board: Board) {
        self.path = path;
        self.canvas = Canvas::default();
        self.canvas.editor.board = board;
        self.canvas.fit_pending = true;
        self.tab = 0;
    }

    fn request(&mut self, ctx: &Context, request: Request) {
        if self.blocked() || self.canvas.busy() {
            self.shell.notice("Finish the current operation first.");
        } else if self.dirty() {
            self.confirm = Some(request);
        } else {
            self.proceed(ctx, request);
        }
    }

    fn proceed(&mut self, ctx: &Context, request: Request) {
        match request {
            Request::New(template) => {
                self.saved = Board::default();
                self.replace(None, template.make());
            }
            Request::Open(path) => self.run(ctx, move || {
                let board = files::load(&path)
                    .with_context(|| format!("Could not open {}", path.display()))?;
                Ok(Done::Loaded(path, board))
            }),
            Request::Close => {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn open(&mut self, ctx: &Context) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Diagram project", &["diagram"])
            .pick_file()
        {
            self.request(ctx, Request::Open(path));
        }
    }

    fn save(&mut self, ctx: &Context, format: Format, choose: bool) {
        if self.blocked() || self.canvas.busy() {
            return;
        }
        let target = if !choose && format == Format::Project {
            self.path.clone()
        } else {
            None
        };
        let path = match target {
            Some(path) => path,
            None => {
                let ext = format.extension();
                let stem = self
                    .path
                    .as_deref()
                    .and_then(|p| p.file_stem())
                    .and_then(|s| s.to_str())
                    .unwrap_or("Board");
                let Some(mut path) = rfd::FileDialog::new()
                    .add_filter(format.title(), &[ext])
                    .set_file_name(format!("{stem}.{ext}"))
                    .save_file()
                else {
                    return;
                };
                if path.extension().is_none() {
                    path.set_extension(ext);
                }
                path
            }
        };
        let board = self.canvas.editor.board.clone();
        self.run(ctx, move || {
            files::save(&board, &path, format)
                .with_context(|| format!("Could not write {}", path.display()))?;
            Ok(Done::Saved(path, format))
        });
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if self.blocked()
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || Popup::is_any_open(ctx)
        {
            return;
        }
        let ctrl = |key| ctx.input(|i| i.modifiers.ctrl && !i.modifiers.alt && i.key_pressed(key));
        if ctrl(Key::O) {
            self.open(ctx);
        } else if ctrl(Key::N) {
            self.request(ctx, Request::New(Template::Blank));
        } else if ctrl(Key::S) {
            self.save(ctx, Format::Project, ctx.input(|i| i.modifiers.shift));
        } else if self.tab == 0 && !ctx.wants_keyboard_input() {
            let result = self.canvas.shortcuts(ctx);
            self.report(result);
        }
    }

    fn canvas(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        let name = self
            .path
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled");
        let title = format!("{name}{}", if self.dirty() { "  •" } else { "" });
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding.x = 8.;
            let w = (ui.available_width() - 280.).max(64.);
            ui.allocate_ui(vec2(w, 36.), |ui| {
                ui.set_min_width(w);
                ui.add(Label::new(p::section(&title)).truncate())
                    .on_hover_text(&title);
            });
            if ui
                .add_enabled(self.canvas.editor.can_undo(), Button::new("Undo"))
                .clicked()
            {
                self.canvas.set_tool(Tool::Select);
                self.canvas.editor.undo();
            }
            if ui
                .add_enabled(self.canvas.editor.can_redo(), Button::new("Redo"))
                .clicked()
            {
                self.canvas.set_tool(Tool::Select);
                self.canvas.editor.redo();
            }
            if ui.button("Open").clicked() {
                self.open(ui.ctx());
            }
            if p::primary(ui, t, "Save").clicked() {
                self.save(ui.ctx(), Format::Project, false);
            }
        });
        let result = self.canvas.tools(ui);
        self.report(result);
        self.canvas.view_bar(ui, t);
        ui.add(Label::new(p::small(t, self.canvas.hint())).truncate());
        let result = self.canvas.show(ui);
        self.report(result);
    }

    fn templates(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        ui.heading("Templates");
        ui.label(p::small(
            t,
            "Start a new editable board. Your existing file stays on disk.",
        ));
        ScrollArea::vertical().show(ui, |ui| {
            for template in Template::ALL {
                p::panel(ui, t, |ui| {
                    ui.horizontal(|ui| {
                        let (r, response) =
                            ui.allocate_exact_size(vec2(180., 108.), Sense::click());
                        let painter = ui.painter_at(r);
                        painter.rect_filled(r, 6, Color32::WHITE);
                        let board = template.make();
                        let bounds = board.bounds();
                        if bounds.is_positive() {
                            let zoom = (r.shrink(8.).size() / bounds.size()).min_elem();
                            let view = View {
                                zoom,
                                origin: r.center() - bounds.center().to_vec2() * zoom,
                            };
                            drawing::paint(
                                &board,
                                &mut Screen {
                                    painter: &painter,
                                    view,
                                },
                            );
                        }
                        ui.vertical(|ui| {
                            ui.label(p::section(template.title()));
                            ui.label(p::small(t, template.description()));
                            if response.clicked() || ui.button("Use template").clicked() {
                                self.request(ui.ctx(), Request::New(template));
                            }
                        });
                    });
                });
            }
        });
    }

    fn project(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        ui.heading("Project & export");
        ScrollArea::vertical().show(ui, |ui| {
            p::panel(ui, t, |ui| {
                let board = &self.canvas.editor.board;
                ui.label(p::section(if self.dirty() { "Unsaved changes" } else { "Project" }));
                ui.label(self.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Untitled".into()));
                ui.label(p::small(t, format!("{} shapes   /   {} connectors   /   {} pen strokes",
                    board.nodes.len(), board.links.len(), board.ink.len())));
                ui.horizontal_wrapped(|ui| {
                    if p::primary(ui, t, "Save").clicked() { self.save(ui.ctx(), Format::Project, false); }
                    if ui.button("Save as…").clicked() { self.save(ui.ctx(), Format::Project, true); }
                    if ui.button("Open…").clicked() { self.open(ui.ctx()); }
                    if ui.button("New").clicked() { self.request(ui.ctx(), Request::New(Template::Blank)); }
                });
                ui.label(p::small(t, "The .diagram project stores editable shapes and drawings. Drop a project to open it."));
            });
            p::panel(ui, t, |ui| {
                ui.label(p::section("Export artwork"));
                ui.label(p::small(t, "Whole drawing on white, with a 24-unit border. The editing grid and selection are omitted."));
                let r = self.canvas.editor.board.bounds().expand(24.);
                ui.add_enabled_ui(r.is_positive(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("PNG scale");
                        ui.add(Slider::new(&mut self.png_scale, 1..=4).suffix("×"));
                        if r.is_positive() {
                            ui.label(format!("{} × {} px", r.width().ceil() as u32 * self.png_scale, r.height().ceil() as u32 * self.png_scale));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if p::primary(ui, t, "Export SVG…").clicked() { self.save(ui.ctx(), Format::Svg, true); }
                        if ui.button("Export PNG…").clicked() { self.save(ui.ctx(), Format::Png(self.png_scale), true); }
                    });
                });
                ui.label(p::small(t, "SVG keeps vector shapes and text. PNG supports up to 8,192 px per edge and 32 megapixels."));
            });
        });
    }

    fn dialogs(&mut self, ctx: &Context) {
        let t = self.shell.t;
        if self.worker.is_some() {
            Modal::new("working".into())
                .frame(p::card(t))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Processing file…");
                    });
                });
        } else if let Some(error) = &self.error {
            if p::dialog(ctx, t, "Could not complete", |ui| {
                ui.label(error);
                ui.button("OK").clicked()
            }) {
                self.error = None;
            }
        } else if self.confirm.is_some() {
            let mut discard = false;
            if p::dialog(ctx, t, "Discard unsaved changes?", |ui| {
                ui.label("This replaces the current drawing. Cancel and save first to keep your changes.");
                ui.horizontal(|ui| {
                    discard = ui.button("Discard").clicked();
                    p::primary(ui, t, "Cancel").clicked() || discard
                })
                .inner
            }) && let Some(request) = self.confirm.take()
                && discard
            {
                self.proceed(ctx, request);
            }
        }
    }
}

impl eframe::App for Diagram {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.poll();
        if !self.closing
            && ctx.input(|i| i.viewport().close_requested())
            && (self.dirty() || self.blocked() || self.canvas.busy())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if !self.blocked() {
                self.request(ctx, Request::Close);
            }
        }
        if ctx.input(|i| i.pointer.any_pressed()) {
            self.canvas.editor.finish_group();
        }
        self.shortcuts(ctx);
        let paths = p::dropped(ctx);
        match paths.as_slice() {
            [] => {}
            [path] if Format::Project.accepts(path) => {
                self.request(ctx, Request::Open(path.clone()))
            }
            _ => self.shell.notice("Drop one .diagram project at a time."),
        }
        let old = self.tab;
        self.shell.nav(
            ctx,
            &mut self.tab,
            &[
                ("\u{e70f}", "Canvas"),
                ("\u{e8a9}", "Templates"),
                ("\u{e74e}", "Project & export"),
            ],
            "Ctrl+O   Open\nCtrl+S   Save\nCtrl+Z   Undo\nF   Fit board",
        );
        if old != self.tab {
            self.canvas.set_tool(Tool::Select);
        }
        let t = self.shell.t;
        if self.tab == 0 && self.canvas.inspector {
            SidePanel::right("properties")
                .resizable(false)
                .exact_width(240.)
                .frame(Frame::NONE.fill(t.panel).inner_margin(Margin::same(12)))
                .show(ctx, |ui| {
                    ui.add_enabled_ui(!self.blocked(), |ui| {
                        let response =
                            ScrollArea::vertical().show(ui, |ui| self.canvas.inspect(ui, t));
                        self.report(response.inner);
                    });
                });
        }
        p::body(t).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 7.;
            ui.add_enabled_ui(!self.blocked(), |ui| match self.tab {
                0 => self.canvas(ui),
                1 => self.templates(ui),
                _ => self.project(ui),
            });
        });
        self.dialogs(ctx);
        self.shell.finish(ctx);
    }
}
