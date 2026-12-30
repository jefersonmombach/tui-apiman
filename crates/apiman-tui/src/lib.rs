//! Interactive terminal workspace of tui-apiman.

// The workspace depends on these crates from its first code on. The lines below keep the
// unused-dependency lint quiet until the modules that use them exist.
use apiman_core as _;
use apiman_engine as _;

#[doc(hidden)]
pub mod app;
#[doc(hidden)]
pub mod clipboard;
#[doc(hidden)]
pub mod external_editor;
#[doc(hidden)]
pub mod input;
#[doc(hidden)]
pub mod log;
#[doc(hidden)]
pub mod paths;
#[doc(hidden)]
pub mod preferences;
#[doc(hidden)]
pub mod render;
#[doc(hidden)]
pub mod runtime;
#[doc(hidden)]
pub mod tasks;
#[doc(hidden)]
pub mod terminal;
#[doc(hidden)]
pub mod text;
#[doc(hidden)]
pub mod viewer;
