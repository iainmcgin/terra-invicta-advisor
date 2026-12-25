//! A file of JSON lines in the folder of a campaign, which only grows. Several servers can add to
//! it. For what is lost with a file: a line that cannot be read costs only itself.

use std::io;

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::folder::{Campaign, Folder};
use super::journal::MOST_BYTES;

#[derive(Debug)]
pub(super) struct Lines<L> {
    pub campaign: Campaign,
    name: &'static str,
    /// The end of the last whole line that was read.
    end: u64,
    /// Whether there is half a line at the end. A crash leaves one, and also a server that is
    /// writing at that moment.
    pub torn: bool,
    pub all: Vec<L>,
    /// The lines that could not be read: for each, the number of readable lines before it.
    pub damaged: Vec<usize>,
}

impl<L: DeserializeOwned + Serialize> Lines<L> {
    pub fn open(folder: &Folder, campaign: Campaign, name: &'static str) -> io::Result<Self> {
        let mut lines = Self {
            campaign,
            name,
            end: 0,
            torn: false,
            all: Vec::new(),
            damaged: Vec::new(),
        };
        lines.refresh(folder)?;
        Ok(lines)
    }

    /// Reads what another server added.
    pub fn refresh(&mut self, folder: &Folder) -> io::Result<()> {
        let (mut bytes, length) =
            folder.read_from(self.campaign, self.name, self.end, MOST_BYTES)?;
        if length < self.end {
            // Another program replaced the file.
            *self = Self::open(folder, self.campaign, self.name)?;
            return Ok(());
        }
        let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        self.torn = whole < bytes.len();
        bytes.truncate(whole);
        for line in bytes.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
            match serde_json::from_slice(line) {
                Ok(line) => self.all.push(line),
                Err(_) => self.damaged.push(self.all.len()),
            }
        }
        self.end += whole as u64;
        Ok(())
    }

    /// Adds lines to the file. Call it only with the lock, and after `refresh`.
    pub fn append(&mut self, folder: &Folder, lines: &[L]) -> io::Result<()> {
        let mut text = if self.torn { "\n" } else { "" }.to_string();
        for line in lines {
            text.push_str(&serde_json::to_string(line)?);
            text.push('\n');
        }
        if self.end + text.len() as u64 > MOST_BYTES {
            return Err(io::Error::other(format!(
                "their file has reached its limit of {} MB",
                MOST_BYTES >> 20
            )));
        }
        folder.append(self.campaign, self.name, text.as_bytes())?;
        self.refresh(folder)
    }
}
