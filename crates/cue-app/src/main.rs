//! Entry point for Cue's Dioxus web application.

mod api;
mod app;
mod clock;
mod components;
mod crash;
#[cfg(debug_assertions)]
mod demo;
mod import_session;
mod library_logic;
mod local_cache;
mod pwa;
mod sanitize;
mod screens;
mod state;
mod storage;
mod storage_safety;
mod styles;
mod sync_client;
mod tint;
mod transfer;

fn main() {
    crash::install_panic_hook();
    dioxus::launch(app::App);
}
