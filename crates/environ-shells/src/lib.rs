//! Shell adapters: quoting, snippet rendering, loader blocks, import scanners,
//! fresh-session launch arguments and probe commands for all supported shells.

pub mod adapters;
pub mod markers;
pub mod quoting;
pub mod registry;

pub use registry::{adapter, all_adapters};
