use super::{
    board::{Board, INK, Ink, Kind, Node, Selection, TEAL},
    canvas::{Canvas, Tool},
    editor::{Editor, Group},
    files::{self, Format},
    templates::{self, Layout, Template},
};
use emath::{Pos2, Rect, pos2, vec2};
use pulse_ui::egui::{self, Event, Modifiers, PointerButton, RawInput};
use resvg::tiny_skia::Pixmap;

#[test]
fn project_round_trip_and_invalid_graph_rejection() {
    for template in Template::ALL {
        let mut board = template.make();
        board.ink.push(Ink {
            id: board.next_id(),
            color: INK,
            width: 3.,
            points: vec![pos2(-5., 5.), pos2(2.25, 9.)],
        });
        let bytes = serde_json::to_vec(&board).unwrap();
        assert_eq!(files::decode(&bytes).unwrap(), board);
    }
    let rejected =
        |board: &Board| assert!(files::decode(&serde_json::to_vec(board).unwrap()).is_err());
    let mut board = Template::Flow.make();
    board.version = 2;
    rejected(&board);
    board.version = 1;
    board.links[0].from = board.links[0].to;
    rejected(&board);
    board.links[0].from = 999;
    rejected(&board);
    let mut board = Template::Mind.make();
    board.nodes[0].id = board.links[0].id;
    rejected(&board);
    let mut board = Template::Board.make();
    board.nodes[0].rect.max.x = -90_000.;
    rejected(&board);
    assert!(files::decode(b"not JSON").is_err());
}

#[test]
fn project_file_replacement_is_validated_first() {
    let file = tempfile::Builder::new()
        .suffix(".diagram")
        .tempfile_in(".")
        .unwrap()
        .into_temp_path();
    let mut board = Template::System.make();
    files::save(&board, &file, Format::Project).unwrap();
    let original = board.clone();
    board.nodes.clear();
    assert!(files::save(&board, &file, Format::Project).is_err());
    assert_eq!(files::load(&file).unwrap(), original);
}

#[test]
fn copy_rekeys_subgraph_and_deletion_is_reversible() {
    let mut edit = Editor::default();
    edit.board = Template::Flow.make();
    edit.selected = Selection::from([1, 2]);
    let original = edit.board.clone();
    edit.copy().unwrap();
    edit.paste().unwrap();
    let link = edit.board.links.last().unwrap();
    assert!(edit.selected.contains(&link.from) && edit.selected.contains(&link.to));
    assert!(![1, 2].contains(&link.to));
    assert_eq!(edit.board.links.len(), original.links.len() + 1);
    assert_eq!(
        edit.board.nodes.last().unwrap().rect,
        original.nodes[1].rect.translate(vec2(20., 20.))
    );
    let copied = edit.board.clone();
    edit.select(link.from);
    edit.delete().unwrap();
    edit.board.validate().unwrap();
    assert_eq!(edit.board.links, original.links);
    edit.undo();
    assert_eq!(edit.board, copied);
    edit.undo();
    assert_eq!(edit.board, original);
    edit.redo();
    assert_eq!(edit.board, copied);
    edit.undo();
    edit.add(Kind::Text, Pos2::ZERO).unwrap();
    assert!(!edit.can_redo());
}

#[test]
fn edits_coalesce_and_invalid_edits_roll_back() {
    let mut edit = Editor::default();
    edit.add(Kind::Note, Pos2::ZERO).unwrap();
    let old = edit.board.clone();
    for ch in "abc".chars() {
        edit.change(Some(Group::Label(1)), |b| b.nodes[0].text.push(ch))
            .unwrap();
    }
    assert!(edit.change(None, |b| b.nodes[0].font = f32::NAN).is_err());
    assert!(edit.board.nodes[0].text.ends_with("abc"));
    edit.undo();
    assert_eq!(edit.board, old);
}

#[test]
fn layout_handles_cycles_and_connectors_follow_resized_shapes() {
    let mut edit = Editor::default();
    for kind in [Kind::Process, Kind::Decision, Kind::Topic] {
        edit.add(kind, Pos2::ZERO).unwrap();
    }
    edit.connect(1, 2, true, true).unwrap();
    edit.connect(2, 3, false, true).unwrap();
    edit.connect(3, 1, true, false).unwrap();
    templates::arrange(&mut edit.board, Layout::Across);
    let b = &mut edit.board;
    let first = b.nodes[0].rect;
    assert!(first.right() < b.nodes[1].rect.left());
    assert!(b.nodes[1].rect.right() < b.nodes[2].rect.left());
    b.links.pop(); // The return edge runs over both forward connectors.
    b.nodes[0].rect.max.x += 20.;
    let path = b.links[0].route(&b.nodes[0], &b.nodes[1]);
    assert_eq!(path[0], b.nodes[0].rect.right_center());
    assert_eq!(*path.last().unwrap(), b.nodes[1].rect.left_center());
    assert_eq!(b.hit(path[1], 2.), Some(b.links[0].id));
    assert_eq!(b.hit(b.nodes[1].rect.left_top(), 2.), None);
    let r = Rect::from_min_max(first.min, b.nodes[1].rect.max).expand(20.);
    assert_eq!(b.enclosed(r), Selection::from([1, 2]));
}

#[test]
fn export_escapes_text_and_rasterizes_board_not_ui() {
    let mut b = Board::default();
    let mut node = Node::new(1, Kind::Process, pos2(-222., 555.));
    node.fill = TEAL;
    node.text = "A&B <x>".into();
    b.nodes.push(node);
    let xml = files::svg(&b).unwrap();
    assert!(xml.contains("A&amp;B &lt;x&gt;"));
    assert!(!xml.contains("A&B <x>"));
    let bitmap = Pixmap::decode_png(&files::png(&b, 2).unwrap()).unwrap();
    assert_eq!((bitmap.width(), bitmap.height()), (416, 256));
    assert_eq!(bitmap.pixel(0, 0).unwrap().red(), 255);
    assert_eq!(bitmap.pixel(80, 80).unwrap().red(), TEAL[0]);
    let dark = (105..150).any(|y| (130..282).any(|x| bitmap.pixel(x, y).unwrap().red() < 60));
    assert!(dark, "label should be visible inside the filled shape");
    b.nodes.push(Node::new(2, Kind::Topic, pos2(10_000., 0.)));
    assert!(files::png(&b, 1).is_err());
    assert!(files::svg(&b).is_ok());
    assert!(files::svg(&Board::default()).is_err());
}

#[test]
fn fit_includes_distant_shapes_and_pen_extents() {
    let mut c = Canvas::default();
    c.editor.add(Kind::Topic, pos2(49_000., 900.)).unwrap();
    c.editor
        .draw(Ink {
            id: 2,
            points: vec![pos2(-49_000., -500.), pos2(-49_998., 0.)],
            color: INK,
            width: 32.,
        })
        .unwrap();
    let window = Rect::from_min_size(pos2(280., 200.), vec2(460., 260.));
    c.fit(window);
    assert!(window.contains_rect(c.view(window).rect(c.editor.board.bounds())));
}

#[test]
fn headless_pointer_gestures_edit_real_canvas() {
    let ctx = egui::Context::default();
    pulse_ui::fonts(&ctx);
    let mut c = Canvas::default();
    c.snap = false;
    let mut frame = Rect::NOTHING;
    let mut step = |c: &mut Canvas, events: Vec<Event>| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                frame = ui.available_rect_before_wrap();
                c.show(ui).unwrap();
            });
        });
        frame
    };
    let rect = step(&mut c, Vec::new());
    let mut drag = |c: &mut Canvas, a: Pos2, b: Pos2| {
        let press = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        step(c, vec![Event::PointerMoved(a), press(a, true)]);
        step(c, vec![Event::PointerMoved(b)]);
        step(c, vec![press(b, false)]);
    };
    let a = rect.center() - vec2(140., 0.);
    let b = rect.center() + vec2(140., 0.);
    for point in [a, b] {
        c.set_tool(Tool::Place(Kind::Process));
        drag(&mut c, point, point);
    }
    assert_eq!(c.editor.board.nodes.len(), 2);
    c.set_tool(Tool::Link);
    drag(&mut c, a, b);
    assert_eq!(c.editor.board.links.len(), 1);
    c.set_tool(Tool::Select);
    drag(&mut c, a, a + vec2(10., 40.));
    let moved = c.editor.board.nodes[0].rect;
    assert_eq!(moved.center(), c.view(rect).world(a + vec2(10., 40.)));
    let grip = c.view(rect).screen(moved.max);
    drag(&mut c, grip, grip + vec2(32., 24.));
    assert_eq!(
        c.editor.board.nodes[0].rect.size(),
        moved.size() + vec2(32., 24.)
    );
    c.editor.undo();
    assert_eq!(c.editor.board.nodes[0].rect, moved);
    c.set_tool(Tool::Pen);
    drag(&mut c, a, b);
    assert_eq!(c.editor.board.ink.len(), 1);
    let fixed = c.view(rect).world(b);
    c.zoom_at(rect, b, 1.75);
    assert!(fixed.distance(c.view(rect).world(b)) < 0.01);
}
