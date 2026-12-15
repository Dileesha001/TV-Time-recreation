//! Entry point for Cue's Dioxus web application.

mod api;
mod app;
mod clock;
mod components;
#[cfg(debug_assertions)]
mod demo;
mod library_logic;
mod screens;
mod state;
mod storage;
mod styles;
mod tint;
mod transfer;

fn main() {
    dioxus::launch(app::App);
}
