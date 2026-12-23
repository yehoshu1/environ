//! Environ GPUI application library (view + controller) used by the binary and UI tests.

pub mod app;
pub mod state;
pub mod view;

#[cfg(all(test, feature = "test-support"))]
mod ui_tests;

pub use app::EnvironApp;
