//! Environ core domain: shell-agnostic data, validation, resolution and plan types.

pub mod catalog;
pub mod model;
pub mod resolution;
pub mod validation;

pub use catalog::{KNOWN_VARIABLES, KnownVariable};
pub use model::*;
pub use resolution::{is_effective, resolve_for_shell, resolved_difference_count};
pub use validation::{is_valid_name, validate_state, validate_variable};

/// Markers delimiting Environ's managed loader block in startup files.
pub const LOADER_START: &str = "# >>> environ:managed-loader v1 >>>";
pub const LOADER_END: &str = "# <<< environ:managed-loader v1 <<<";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
