//! What Ferret and the process that holds the menu of Windows say to each other: one line of
//! JSON each time. It is here so that both ends agree, and it is built on every system.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The argument with which Ferret starts that process.
pub const ARGUMENT: &str = "--shell-menu";

/// First, from Ferret: the files, all of one folder, or the folder whose background it is.
#[derive(Debug, Serialize, Deserialize)]
pub struct Question {
    pub paths: Vec<PathBuf>,
    /// The menu of the empty space of the one folder in `paths`, not of it as a file.
    #[serde(default)]
    pub background: bool,
}

/// One entry of the menu that Windows makes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// What is sent back to run it.
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub label: String,
    /// The name Windows knows it by, if it has one: `open`, `properties`…
    #[serde(default)]
    pub verb: String,
    #[serde(default)]
    pub enabled: bool,
    /// A line between entries: nothing else of it counts.
    #[serde(default)]
    pub line: bool,
    /// Those of its menu at the side.
    #[serde(default)]
    pub children: Vec<Item>,
}

/// The answer to the question.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Items(Vec<Item>),
    Failed(String),
}

/// Then, from Ferret, if one is chosen.
#[derive(Debug, Serialize, Deserialize)]
pub struct Order {
    pub run: u32,
}
