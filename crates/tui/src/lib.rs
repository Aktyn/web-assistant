mod common;
mod config_data;
mod data;
mod editor;
mod highlighter;
mod manager;
mod tree;
mod ui;

pub mod inline;
pub use highlighter::{highlight_code, highlight_code_lang};
pub use manager::render_tui;
