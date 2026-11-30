//! Miga's folder tree and the rules that decide what is protected or worth reviewing.
//!
//! Ported from the legacy `mapbuilder.cs`. The tree is an arena: nodes refer to each other
//! by index and keep only their own name, so memory grows with names rather than with
//! full paths. Paths are compared case-insensitively, like the Windows file system.
#![forbid(unsafe_code)]

mod build;
pub mod layout;
pub mod rules;
mod tree;

pub use build::{Context, Listing};
pub use tree::{Map, Node, NodeId};
