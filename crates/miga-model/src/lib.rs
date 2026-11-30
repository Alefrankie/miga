//! Miga's folder tree and the rules that decide what is protected or worth reviewing.
//!
//! Ported from `mapbuilder.cs`. The tree is an arena: nodes refer to each other by index.
//! Paths stay as the scanner printed them and are compared case-insensitively, like the
//! Windows file system and the C# version.
#![forbid(unsafe_code)]

pub mod layout;
pub mod rules;
mod tree;

pub use tree::{Map, Node, NodeId};
