#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod board;
mod canvas;
mod controls;
mod drawing;
mod editor;
mod files;
mod templates;
#[cfg(test)]
mod tests;

fn main() {
    pulse_ui::run("Diagram", |_, shell| app::Diagram::new(shell));
}
