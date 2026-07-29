//! Windowed front-end for Code-OSS Rust.
//!
//! Uses egui/eframe with the OpenGL backend, which is what makes one binary
//! work on macOS, Windows and Linux without per-platform UI code.

pub mod app;
pub mod input;
pub mod metrics;

pub use app::{run, CodeApp};
pub use metrics::Metrics;
