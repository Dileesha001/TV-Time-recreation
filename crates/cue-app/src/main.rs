//! Entry point for Cue's Dioxus web application.

mod api;
mod app;
mod clock;
mod components;
mod library_logic;
mod screens;
mod state;
mod storage;
mod styles;
mod tint;

fn main() {
    dioxus::launch(app::App);
}
