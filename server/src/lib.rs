//! Terra Invicta campaign advisor: an MCP server that answers from the files that the mod writes.
//!
//! # From a question to an answer
//!
//! 1. The mod in the game writes `snapshot.dat`, `odds.dat`, `screen.dat` and `log.dat`. Their
//!    schemas are in `contract/`, and `build.rs` makes the types in [`contract`] from them.
//! 2. [`store`] reads a file, checks it against its schema and says how old it is.
//! 3. [`tools`] has the list of tools. For each call it loads the present files, asks the module of
//!    the tool, and adds what every answer needs, such as `stale` and `errors`.
//! 4. The module of the tool makes the answer as JSON, from the snapshot and, for some, from the
//!    game's own files ([`templates`]) and from what was kept earlier ([`history`]).
//!
//! Beside the calls, one thread of [`history`] checks the snapshot every 30 seconds and the screen
//! every 5, and records what the player could see. `history/folder.rs` has the only code that writes.
//!
//! # `unknown`
//!
//! The server never knows more than the player. In the files, a `null` whose name is in the
//! `unknown` list of its record is not known: hidden from the player, not ready, or failed to read.
//! Any other `null` means that there is none, unless an older mod wrote the file: `older_files`,
//! `older_mod` and `mod_version` cover that. For a map such as `resources`, a missing key is listed
//! as `resources.Antimatter`.
//!
//! So whoever reads a field asks `unknown` first, and an answer never makes a 0 or "none" of what
//! is not known. `docs/visibility.md` says what is exported when.
//!
//! # The modules
//!
//! - **Files:** `contract`, `store`, `older_files` and `older_mod` (files of an older mod),
//!   `mod_version`, `templates`, `history`, `places`.
//! - **The present:** `campaign`, `councilors`, `orgs`, `space_bodies`, `open_screen`, `query`,
//!   `control_points`, `tech_race`, `unidentified`.
//! - **Missions:** `odds`, `missions`, `check_plan`, `briefing`, `no_odds`, `steps`, `target`,
//!   `mission_texts`, `endings`.
//! - **Plans and prices:** `forecast`, `nation_value`, `nation_potential`, `priorities`, `shares`,
//!   `research`, `augmentations`, `rivals`, `trade_value`,
//!   `trade_window`.
//! - **The past:** `changes`, `search_log`, `events`, `ledger`, `notes`, `continuity`.
//! - **The game's rules and names:** `rules`, `effects`, `traits`, `names`.

mod augmentations;
mod briefing;
mod campaign;
mod changes;
mod check_plan;
mod continuity;
pub mod contract;
mod control_points;
mod councilors;
mod effects;
mod endings;
mod events;
mod forecast;
pub mod history;
mod ledger;
mod mission_texts;
mod missions;
mod mod_version;
mod names;
mod nation_potential;
mod nation_value;
mod no_odds;
mod notes;
mod odds;
mod older_files;
mod older_mod;
mod open_screen;
mod orgs;
pub mod places;
mod priorities;
mod query;
#[cfg(test)]
mod real_game;
mod research;
mod rivals;
mod rounding;
mod rules;
mod search_log;
mod shares;
mod space_bodies;
mod steps;
pub mod store;
mod target;
mod tech_race;
pub mod templates;
pub mod tools;
mod trade_value;
mod trade_window;
mod traits;
mod unidentified;
