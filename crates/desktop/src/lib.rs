//! BiosTuner's desktop app with a Slint UI: the window is drawn by the program itself (no web view). `app` holds what
//! the window shows and does, `wire` connects the window's callbacks to it, `real` is the program's backend and
//! `mock` (feature "mock") the stand-in of the tests and screenshots.

pub mod api;
pub mod app;
pub mod fmt;
pub mod layout;
#[cfg(feature = "mock")]
pub mod mock;
pub mod real;
pub mod wire;

slint::include_modules!();
