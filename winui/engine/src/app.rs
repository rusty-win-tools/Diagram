use anyhow::{Context, Result, ensure};
use emath::{Pos2, Rect, vec2};
use rusty_diagram_engine::{
    board::{Board, Color, Id, Ink as Stroke, Kind, Selection},
    drawing,
    editor::Editor,
    files::{self, Format},
    templates::{self, Layout, Template},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Component, Path, PathBuf};

#[derive(Default)]
pub struct Engine {
    edit: Editor,
    saved: Board,
    name: Option<String>,
    destination: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Batch {
    Copy,
    Duplicate,
    Move,
    Delete,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Command {
    State,
    Templates,
    New {
        template: usize,
        discard: bool,
    },
    Open {
        paths: [PathBuf; 1],
        discard: bool,
        #[serde(default)]
        copy: bool,
    },
    SaveCurrent,
    Save {
        path: PathBuf,
        format: String,
        scale: u32,
        replace: bool,
    },
    Add {
        kind: Kind,
        at: [f32; 2],
    },
    Connect {
        from: Id,
        to: Id,
        elbow: Option<bool>,
        arrow: Option<bool>,
    },
    Target {
        at: [f32; 2],
    },
    Enclose {
        start: [f32; 2],
        end: [f32; 2],
        ids: Selection,
    },
    Group {
        action: Batch,
        ids: Selection,
        delta: Option<[f32; 2]>,
    },
    Paste,
    Draw {
        points: Vec<[f32; 2]>,
        color: Color,
        width: f32,
    },
    Move {
        id: Id,
        dx: f32,
        dy: f32,
    },
    Resize {
        id: Id,
        width: f32,
        height: f32,
    },
    Shape {
        id: Id,
        kind: Kind,
        text: String,
        color: Color,
        fill: Color,
        font: f32,
        width: f32,
        height: f32,
    },
    Connector {
        id: Id,
        text: String,
        color: Color,
        elbow: bool,
        arrow: bool,
        reverse: bool,
    },
    Ink {
        id: Id,
        color: Color,
        width: f32,
    },
    Layer {
        id: Id,
        front: bool,
    },
    Arrange {
        layout: String,
    },
    Duplicate {
        id: Id,
    },
    Delete {
        id: Id,
    },
    Undo,
    Redo,
}

fn local(path: &Path) -> Result<()> {
    ensure!(
        crate::store::local(path) && !path.components().any(|p| p == Component::ParentDir),
        "Choose a local file on a drive"
    );
    Ok(())
}

fn reviewed(path: &Path) -> Result<Board> {
    local(path)?;
    ensure!(Format::Project.accepts(path), "Open a .diagram project");
    ensure!(
        path.symlink_metadata()?.is_file(),
        "Choose a regular project file, not a folder or link."
    );
    files::load(path)
}

fn save_as(board: &Board, path: &Path, format: Format, replace: bool) -> Result<()> {
    local(path)?;
    ensure!(
        format.accepts(path),
        "Choose a .{} filename",
        format.extension()
    );
    if replace {
        if path.try_exists()? {
            ensure!(
                path.symlink_metadata()?.is_file(),
                "Replace a regular file, not a link."
            );
        }
        return files::save(board, path, format);
    }
    // The classic writer replaces its destination. Stage a new export in the
    // same directory so a file appearing after review cannot be overwritten.
    let staged = tempfile::Builder::new()
        .suffix(&format!(".{}", format.extension()))
        .tempfile_in(path.parent().context("Choose a folder")?)?
        .into_temp_path();
    files::save(board, &staged, format)?;
    staged
        .persist_noclobber(path)
        .map_err(|error| error.error)?;
    Ok(())
}

fn redraw(board: &Board, command: &Command) -> Result<Selection> {
    use Command::*;
    let mut ids = match command {
        Shape { id, .. } | Resize { id, .. } | Connector { id, .. } | Ink { id, .. } => {
            Selection::from([*id])
        }
        // The window already translates the selected shapes and strokes locally.
        Group {
            action: Batch::Move,
            ..
        } => Selection::new(),
        _ => anyhow::bail!("Only a move, resize or details edit has a live preview."),
    };
    let moved = match command {
        Group { ids, .. } => ids,
        _ => &ids,
    };
    let links = board
        .links
        .iter()
        .filter(|link| moved.contains(&link.from) || moved.contains(&link.to))
        .map(|link| link.id)
        .collect::<Vec<_>>();
    ids.extend(links);
    Ok(ids)
}

fn validate_selection(board: &Board, ids: &Selection) -> Result<()> {
    ensure!(
        board.ids().filter(|id| ids.contains(id)).count() == ids.len(),
        "One of the selected objects is no longer on this board."
    );
    Ok(())
}

impl Engine {
    pub fn handle(&mut self, request: &Value) -> Result<Value> {
        use Command::*;
        let preview = request["op"] == "preview";
        let command = serde_json::from_value::<Command>(
            if preview { &request["change"] } else { request }.clone(),
        )?;
        let mut draft = Editor::default();
        let affected = preview
            .then(|| redraw(&self.edit.board, &command))
            .transpose()?;
        let edit = if preview {
            draft.board = self.edit.board.clone();
            &mut draft
        } else {
            &mut self.edit
        };
        let node = |b: &Board, id| {
            b.nodes
                .iter()
                .position(|s| s.id == id)
                .context("Select a shape")
        };
        let require_discard = |confirmed: bool| {
            ensure!(confirmed, "Confirm discarding unsaved changes");
            Ok(())
        };
        match command {
            State => {}
            Templates => {
                return Ok(json!(Template::ALL.map(|template| {
                    let board = template.make();
                    let mut figures = vec![];
                    drawing::paint(&board, &mut figures);
                    json!({
                        "title":template.title(), "description":template.description(),
                        "figures":figures,
                        "bounds":(!figures.is_empty()).then(||drawing::bounds(board.bounds())),
                    })
                })));
            }
            New { template, discard } => {
                require_discard(discard || self.saved == edit.board)?;
                let board = Template::ALL
                    .get(template)
                    .context("Choose a template")?
                    .make();
                board.validate()?;
                *edit = Editor::default();
                edit.board = board;
                self.saved = Board::default();
                self.name = None;
                self.destination = None;
            }
            Open {
                paths: [path],
                discard,
                copy,
            } => {
                require_discard(discard || self.saved == edit.board)?;
                let board = reviewed(&path)?;
                *edit = Editor::default();
                self.saved = board.clone();
                edit.board = board;
                self.name = path.file_name().map(|n| n.to_string_lossy().into());
                self.destination = (!copy).then_some(path);
            }
            SaveCurrent => {
                let path = self
                    .destination
                    .as_deref()
                    .context("Choose Save as first.")?;
                ensure!(
                    reviewed(path)? == self.saved,
                    "The original project has changed. Use Save as to keep both drawings."
                );
                files::save(&edit.board, path, Format::Project)?;
                self.saved = edit.board.clone();
            }
            Save {
                path,
                format,
                scale,
                replace,
            } => {
                let format = match format.as_str() {
                    "diagram" => Format::Project,
                    "png" => Format::Png(scale),
                    "svg" => Format::Svg,
                    _ => anyhow::bail!("Choose .diagram, .png or .svg"),
                };
                save_as(&edit.board, &path, format, replace)?;
                if format == Format::Project {
                    self.saved = edit.board.clone();
                    self.name = path.file_name().map(|n| n.to_string_lossy().into());
                    self.destination = Some(path);
                }
            }
            Add { kind, at } => edit.add(kind, Pos2::from(at))?,
            Draw {
                points,
                color,
                width,
            } => {
                let id = edit.board.next_id();
                edit.draw(Stroke {
                    id,
                    points: points.into_iter().map(Pos2::from).collect(),
                    color,
                    width,
                })?;
            }
            Connect {
                from,
                to,
                elbow,
                arrow,
            } => edit.connect(from, to, elbow.unwrap_or(false), arrow.unwrap_or(true))?,
            Target { at } => return Ok(json!({"id":edit.board.shape_at(at.into())})),
            Enclose {
                start,
                end,
                mut ids,
            } => {
                validate_selection(&edit.board, &ids)?;
                ids.extend(
                    edit.board
                        .enclosed(Rect::from_two_pos(start.into(), end.into())),
                );
                edit.selected = ids;
            }
            Group { action, ids, delta } => {
                ensure!(!ids.is_empty(), "Select one or more objects first.");
                validate_selection(&edit.board, &ids)?;
                match action {
                    Batch::Move => {
                        let [x, y] = delta.context("Choose a movement.")?;
                        ensure!(
                            edit.board.nodes.iter().any(|n| ids.contains(&n.id))
                                || edit.board.ink.iter().any(|s| ids.contains(&s.id)),
                            "Move shapes or ink, not a connector by itself."
                        );
                        edit.change(None, |board| board.translate(&ids, vec2(x, y)))?;
                        edit.selected = ids;
                    }
                    Batch::Copy | Batch::Duplicate => {
                        edit.selected = ids;
                        edit.copy()?;
                        if matches!(action, Batch::Duplicate) {
                            edit.paste()?;
                        }
                    }
                    Batch::Delete => {
                        edit.selected = ids;
                        edit.delete()?;
                    }
                }
            }
            Paste => {
                ensure!(
                    edit.can_paste(),
                    "Copy shapes or ink in this drawing first."
                );
                edit.paste()?;
            }
            Move { id, dx, dy } => {
                ensure!(
                    edit.board.nodes.iter().any(|s| s.id == id)
                        || edit.board.ink.iter().any(|s| s.id == id),
                    "Move a shape or pen stroke"
                );
                edit.select(id);
                let ids = edit.selected.clone();
                edit.change(None, |b| b.translate(&ids, vec2(dx, dy)))?;
            }
            Resize { id, width, height } => {
                let i = node(&edit.board, id)?;
                edit.change(None, |b| {
                    let r = &mut b.nodes[i].rect;
                    r.max = r.min + vec2(width, height);
                })?;
                edit.select(id);
            }
            Shape {
                id,
                kind,
                text,
                color,
                fill,
                font,
                width,
                height,
            } => {
                let i = node(&edit.board, id)?;
                edit.change(None, |b| {
                    let n = &mut b.nodes[i];
                    n.kind = kind;
                    n.text = text;
                    n.color = color;
                    n.fill = fill;
                    n.font = font;
                    n.rect.max = n.rect.min + vec2(width, height);
                })?;
                edit.select(id);
            }
            Connector {
                id,
                text,
                color,
                elbow,
                arrow,
                reverse,
            } => {
                let i = edit
                    .board
                    .links
                    .iter()
                    .position(|e| e.id == id)
                    .context("Select a connector")?;
                edit.change(None, |b| {
                    let e = &mut b.links[i];
                    e.caption = text;
                    e.color = color;
                    e.elbow = elbow;
                    e.arrow = arrow;
                    if reverse {
                        std::mem::swap(&mut e.from, &mut e.to);
                    }
                })?;
                edit.select(id);
            }
            Ink { id, color, width } => {
                let i = edit
                    .board
                    .ink
                    .iter()
                    .position(|e| e.id == id)
                    .context("Select a stroke")?;
                edit.change(None, |b| {
                    b.ink[i].color = color;
                    b.ink[i].width = width;
                })?;
                edit.select(id);
            }
            Layer { id, front } => {
                let i = node(&edit.board, id)?;
                edit.change(None, |b| {
                    let n = b.nodes.remove(i);
                    b.nodes.insert(if front { b.nodes.len() } else { 0 }, n);
                })?;
                edit.select(id);
            }
            Arrange { layout } => {
                let layout = match layout.as_str() {
                    "Grid" => Layout::Grid,
                    "Down" => Layout::Down,
                    "Across" => Layout::Across,
                    _ => anyhow::bail!("Choose a layout"),
                };
                edit.change(None, |b| templates::arrange(b, layout))?;
            }
            Duplicate { id } => {
                edit.select(id);
                edit.copy()?;
                edit.paste()?;
            }
            Delete { id } => {
                ensure!(edit.board.ids().any(|i| i == id), "Select an object");
                edit.select(id);
                edit.delete()?;
            }
            Undo => edit.undo(),
            Redo => edit.redo(),
        }
        let b = &edit.board;
        let mut figures = vec![];
        if let Some(ids) = affected {
            drawing::paint_where(b, &mut figures, |id| ids.contains(&id));
            return Ok(json!(figures));
        }
        drawing::paint(b, &mut figures);
        let bounds = (!figures.is_empty()).then(|| b.bounds());
        Ok(json!({
            "name":self.name.as_deref().unwrap_or("Untitled"),
            "dirty": b!=&self.saved, "undo": edit.can_undo(), "redo":edit.can_redo(),
            "selected":edit.only(), "selection":edit.selected, "paste":edit.can_paste(),
            "destination":self.destination, "figures": figures,
            "bounds":bounds.map(drawing::bounds),
            "exportSize":bounds.map(|r| {
                let padded = r.expand(24.);
                [padded.width().ceil() as u32, padded.height().ceil() as u32]
            }),
            "kinds": Kind::ALL.map(|k|json!({"name":k,"title":k.title()})),
            "nodes":b.nodes, "links":b.links,
            "ink":b.ink.iter().map(|i|json!({"id":i.id,"width":i.width,"color":i.color})).collect::<Vec<_>>()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_handoffs_cannot_replace_a_dirty_board() -> Result<()> {
        let mut engine = Engine::default();
        engine.handle(&json!({"op":"add","kind":"Process","at":[0,0]}))?;
        let current = engine.edit.board.clone();
        for paths in [
            json!([]),
            json!(["C:\\one.diagram", "C:\\two.diagram"]),
            json!(["C:\\picture.png"]),
            json!(["relative.diagram"]),
            json!(["C:\\folder\\..\\a.diagram"]),
            json!(["\\\\server\\remote.diagram"]),
        ] {
            let open = json!({"op":"open","paths":paths,"copy":true,"discard":true});
            assert!(engine.handle(&open).is_err());
            assert_eq!(engine.edit.board, current);
            assert!(engine.destination.is_none());
        }
        Ok(())
    }

    #[test]
    fn drag_and_label_previews_route_links_without_changing_the_board_or_history() -> Result<()> {
        let mut engine = Engine::default();
        for x in [0, 300, 600] {
            engine.handle(&json!({"op":"add","kind":"Process","at":[x,0]}))?;
        }
        engine.handle(&json!({"op":"connect","from":1,"to":2}))?;
        let original = engine.handle(&json!({"op":"connect","from":2,"to":3}))?;
        let moved = engine.handle(&json!({"op":"preview","change":{
            "op":"group","action":"move","ids":[1],"delta":[0,100]
        }}))?;
        assert_eq!(moved.as_array().unwrap().len(), 1);
        assert_eq!(moved[0]["id"], 4);
        assert_ne!(moved[0]["paths"], original["figures"][0]["paths"]);
        let trial = engine.handle(&json!({"op":"preview","change":{
            "op":"shape","id":1,"kind":"Decision","text":"First\nSecond","width":220,"height":160,
            "font":18,"color":[5,10,15],"fill":[220,230,240]
        }}))?;
        assert_eq!(trial[1]["id"], 1);
        assert_eq!(trial[1]["lines"][1]["text"], "Second");
        for command in [
            json!({"op":"delete","id":1}),
            json!({"op":"undo"}),
            json!({"op":"new","discard":true,"template":0}),
            json!({"op":"resize","id":1,"width":10,"height":1}),
        ] {
            assert!(
                engine
                    .handle(&json!({"op":"preview","change":command}))
                    .is_err()
            );
        }
        assert_eq!(engine.handle(&json!({"op":"state"}))?, original);
        assert_eq!(
            engine.handle(&json!({"op":"undo"}))?["links"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        Ok(())
    }

    #[test]
    fn marquee_copies_linked_endpoints_and_moves_the_new_group_as_one_edit() -> Result<()> {
        let mut e = Engine::default();
        for x in [0, 200, 500] {
            e.handle(&json!({"op":"add","kind":"Process","at":[x,0]}))?;
        }
        e.handle(&json!({"op":"connect","from":1,"to":2, "elbow":true,"arrow":false}))?;
        let selected =
            e.handle(&json!({"op":"enclose","start":[300,80],"end":[-100,-80],"ids":[]}))?;
        assert_eq!(selected["selection"], json!([1, 2]));
        e.handle(&json!({"op":"group","action":"copy","ids":[1,2]}))?;
        let pasted = e.handle(&json!({"op":"paste"}))?;
        assert_eq!(pasted["selection"], json!([5, 6, 7]));
        assert_eq!(pasted["links"][1]["from"], 5);
        assert_eq!(pasted["links"][1]["to"], 6);
        assert_eq!(pasted["links"][1]["elbow"], true);
        assert_eq!(pasted["links"][1]["arrow"], false);
        let moved =
            e.handle(&json!({"op":"group","action":"move","delta":[0,100],"ids":[5,6,7]}))?;
        assert_ne!(moved["figures"][1]["paths"], pasted["figures"][1]["paths"]);
        assert_eq!(
            e.handle(&json!({"op":"undo"}))?["figures"],
            pasted["figures"]
        );
        assert!(
            e.handle(&json!({"op":"group","action":"delete","ids":[1,88]}))
                .is_err()
        );
        assert_eq!(
            e.handle(&json!({"op":"state"}))?["figures"],
            pasted["figures"]
        );
        Ok(())
    }

    #[test]
    fn links_follow_edits_and_deletion_undo_restores_them() -> Result<()> {
        let mut e = Engine::default();
        e.handle(&json!({"op":"add","kind":"Process","at":[0,0]}))?;
        e.handle(&json!({"op":"add","kind":"Topic","at":[300,0]}))?;
        let linked = e.handle(&json!({"op":"connect","from":1,"to":2}))?;
        let moved = e.handle(&json!({"op":"move","id":1,"dx":40,"dy":0}))?;
        assert_ne!(linked["figures"][0]["paths"], moved["figures"][0]["paths"]);
        let deleted = e.handle(&json!({"op":"delete","id":1}))?;
        assert!(deleted["links"].as_array().unwrap().is_empty());
        assert_eq!(
            e.handle(&json!({"op":"undo"}))?["figures"],
            moved["figures"]
        );
        Ok(())
    }

    #[test]
    fn invalid_commands_leave_the_drawing_intact() -> Result<()> {
        let mut e = Engine::default();
        e.handle(&json!({"op":"new","template":2,"discard":false}))?;
        let original = e.edit.board.clone();
        for req in [
            json!({"op":"resize","id":1,"width":-1,"height":1}),
            json!({"op":"connect","from":1,"to":99}),
            json!({"op":"new","template":0,"discard":false}),
            json!({"op":"draw","points":[[0,0]],"color":[0,0,0],"width":4}),
        ] {
            assert!(e.handle(&req).is_err());
            assert_eq!(original, e.edit.board);
        }
        Ok(())
    }

    #[test]
    fn template_gallery_does_not_replace_work_and_matches_each_editable_board() -> Result<()> {
        let mut e = Engine::default();
        let draft = e.handle(&json!({"op":"add","kind":"Text","at":[80,20]}))?;
        let gallery = e.handle(&json!({"op":"templates"}))?;
        assert_eq!(draft, e.handle(&json!({"op":"state"}))?);
        for (index, preview) in gallery.as_array().unwrap().iter().enumerate() {
            let state = e.handle(&json!({"op":"new","template":index,"discard":true}))?;
            assert_eq!(preview["bounds"], state["bounds"]);
            assert_eq!(preview["figures"], state["figures"]);
        }
        Ok(())
    }

    #[test]
    fn project_and_exports_use_the_same_editable_shapes() -> Result<()> {
        let mut e = Engine::default();
        let state = e.handle(&json!({"op":"new","template":1,"discard":false}))?;
        let b = &e.edit.board;
        assert_eq!(files::decode(&serde_json::to_vec(b)?)?, *b);
        assert_eq!(
            state["figures"].as_array().unwrap().len(),
            b.nodes.len() + b.links.len()
        );
        assert!(files::svg(b)?.contains("Approved?"));
        let png = files::png(b, 2)?;
        assert!(png.starts_with(b"\x89PNG"));
        for (index, offset) in [16, 20].into_iter().enumerate() {
            let pixels = u32::from_be_bytes(png[offset..offset + 4].try_into().unwrap());
            assert_eq!(
                pixels as u64,
                state["exportSize"][index].as_u64().unwrap() * 2
            );
        }
        Ok(())
    }
}
