use crate::board::{Board, Color};
use crate::drawing::{self, Surface};
use anyhow::{Context, Result, ensure};
use emath::{Pos2, Rect};
use resvg::{tiny_skia, usvg};
use std::{
    fmt::Write as _,
    fs::File,
    io::{Read, Write as _},
    path::{Path, PathBuf},
};

const MAX_BYTES: usize = 12 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Project,
    Svg,
    Png(u32),
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Project => "diagram",
            Self::Svg => "svg",
            Self::Png(_) => "png",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Project => "Diagram project",
            Self::Svg => "SVG drawing",
            Self::Png(_) => "PNG image",
        }
    }

    pub fn accepts(self, path: &Path) -> bool {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(self.extension()))
    }
}

pub fn decode(bytes: &[u8]) -> Result<Board> {
    ensure!(bytes.len() <= MAX_BYTES, "Project exceeds 12 MiB");
    let board: Board = serde_json::from_slice(bytes).context("Invalid Diagram JSON")?;
    board.validate()?;
    Ok(board)
}

pub fn load(path: &Path) -> Result<Board> {
    ensure!(Format::Project.accepts(path), "Open a .diagram project");
    let mut bytes = Vec::new();
    let source = File::open(path)?;
    ensure!(source.metadata()?.is_file(), "Expected a project file");
    source
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    decode(&bytes)
}

pub fn save(board: &Board, path: &Path, format: Format) -> Result<()> {
    ensure!(
        format.accepts(path),
        "Choose a .{} filename",
        format.extension()
    );
    board.validate()?;
    let data = match format {
        Format::Project => {
            let data = serde_json::to_vec(board)?;
            ensure!(data.len() <= MAX_BYTES, "Project exceeds 12 MiB");
            data
        }
        Format::Svg => svg(board)?.into_bytes(),
        Format::Png(scale) => png(board, scale)?,
    };
    let mut pending = tempfile::NamedTempFile::new_in(path.parent().context("Choose a folder")?)?;
    pending.write_all(&data)?;
    pending.as_file().sync_all()?;
    pending.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[derive(Default)]
struct Svg {
    xml: String,
    clip: usize,
}

fn hex([r, g, b]: Color) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

impl Surface for Svg {
    fn path(&mut self, points: &[Pos2], fill: Option<Color>, color: Color, width: f32) {
        let element = if fill.is_some() {
            "polygon"
        } else {
            "polyline"
        };
        let fill = fill.map(hex).unwrap_or_else(|| "none".into());
        write!(
            self.xml,
            "<{element} fill=\"{fill}\" stroke=\"{}\" stroke-width=\"{width}\" points=\"",
            hex(color)
        )
        .unwrap();
        for p in points {
            write!(self.xml, "{:.2},{:.2} ", p.x, p.y).unwrap();
        }
        self.xml.push_str("\"/>\n");
    }

    fn text(&mut self, r: Rect, center: Pos2, line: &str, size: f32, color: Color) {
        if line.is_empty() {
            return;
        }
        let escaped = line
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        self.clip += 1;
        let id = self.clip;
        writeln!(self.xml, "<clipPath id=\"t{id}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></clipPath>",
            r.left(), r.top(), r.width(), r.height()).unwrap();
        writeln!(self.xml,"<text clip-path=\"url(#t{id})\" x=\"{}\" y=\"{}\" font-size=\"{size}\" fill=\"{}\">{escaped}</text>",
            center.x, center.y + size * 0.34, hex(color)).unwrap();
    }
}

pub fn svg(board: &Board) -> Result<String> {
    board.validate()?;
    ensure!(
        board.ids().next().is_some(),
        "Add a shape or pen stroke before exporting"
    );
    let r = board.bounds().expand(24.);
    let (w, h) = (r.width().ceil(), r.height().ceil());
    let mut out = Svg::default();
    writeln!(out.xml, "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{} {} {w} {h}\">", r.left(), r.top()).unwrap();
    writeln!(
        out.xml,
        "<rect x=\"{}\" y=\"{}\" width=\"{w}\" height=\"{h}\" fill=\"white\"/>",
        r.left(),
        r.top()
    )
    .unwrap();
    out.xml.push_str("<g stroke-linejoin=\"round\" stroke-linecap=\"round\" font-family=\"Segoe UI, Ubuntu, sans-serif\" text-anchor=\"middle\">\n");
    drawing::paint(board, &mut out);
    out.xml.push_str("</g>\n</svg>");
    Ok(out.xml)
}

pub fn png(board: &Board, scale: u32) -> Result<Vec<u8>> {
    ensure!((1..=4).contains(&scale), "Use a PNG scale between 1 and 4");
    let xml = svg(board)?;
    let r = board.bounds().expand(24.);
    let (w, h) = (
        r.width().ceil() as u32 * scale,
        r.height().ceil() as u32 * scale,
    );
    ensure!(
        w <= 8192 && h <= 8192 && w * h <= 32_000_000,
        "{w} × {h} is too large for PNG. Use a lower scale or SVG (8,192 px per side, 32 MP maximum)."
    );
    let mut options = usvg::Options::default();
    let db = options.fontdb_mut();
    db.load_font_data(epaint_default_fonts::UBUNTU_LIGHT.to_vec());
    let fonts = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
        .join("Fonts");
    for name in ["segoeui.ttf", "seguisym.ttf"] {
        if let Ok(bytes) = std::fs::read(fonts.join(name)) {
            db.load_font_data(bytes);
        }
    }
    let tree = usvg::Tree::from_str(&xml, &options)?;
    let mut pixmap = tiny_skia::Pixmap::new(w, h).context("Cannot allocate PNG")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale as f32, scale as f32),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap.encode_png()?)
}
