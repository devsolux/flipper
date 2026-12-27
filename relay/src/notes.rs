//! The release notes of one version, as `build.rs` bundles them and the About window shows them.
//! They hold text and its look. The destination of a link never gets here.
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notes {
    pub version: String,
    /// `YYYY-MM-DD` as in the changelog.
    pub date: Option<String>,
    pub blocks: Vec<Block>,
}

/// A heading, a paragraph or a code block.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub kind: Kind,
    /// The number of lists and quotations around the block.
    pub depth: usize,
    /// The bullet or number, only at the first block of a list item.
    pub marker: Option<String>,
    pub spans: Vec<Span>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Heading,
    Text,
    Code,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}
