//! The only code in the server that writes files.
//!
//! Everything is inside one state folder. No name comes from a file's contents: a
//! campaign's folder has a number, and the files in it have fixed names. No link in it is
//! followed. The state folder itself can be reached through a link, because the player chose it.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const LOCK: &str = "lock";
pub(super) const HISTORY: &str = "history.jsonl";
pub(super) const NOTES: &str = "notes.json";
/// The game's log with its reports, and what the player did. An older server does not know it.
pub(super) const LOG: &str = "log.jsonl";
/// Notes of kinds that an older server would refuse, with all others in the same file.
pub(super) const PLANS: &str = "plans.json";
/// The orgs of other factions that were seen. An older server does not know it.
pub(super) const ORGS: &str = "orgs.jsonl";
/// What other factions answered in the trade window. An older server does not know it.
pub(super) const ANSWERS: &str = "answers.jsonl";
const CAMPAIGN: &str = "campaign-";

/// How long to wait for the lock. Another server holds it for some milliseconds at a time.
const LOCK_PATIENCE: Duration = Duration::from_secs(2);

/// How long to wait for a file that another program holds on Windows. The errors after it say that
/// one does.
const FILE_PATIENCE: Duration = Duration::from_millis(500);
const ACCESS_DENIED: i32 = 5;
const SHARING_VIOLATION: i32 = 32;

/// The state folder, which exists and is neither the game's nor the mod's.
#[derive(Clone, Debug)]
pub(super) struct Folder {
    root: PathBuf,
}

/// The lock on the state folder, held until it is dropped. The kernel frees it if the server is
/// killed.
pub(super) struct Lock(#[expect(dead_code, reason = "dropping it unlocks")] File);

/// The folder of one campaign, by its number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Campaign(u32);

impl Folder {
    /// Opens the folder, and makes it if it is not there. Refuses one inside `keep_out`.
    pub fn open(root: &Path, keep_out: &[PathBuf]) -> Result<Self, String> {
        let failed = |error: io::Error| format!("{} cannot be used: {error}", root.display());
        // This check comes before the folder is made. A folder that is not there yet is judged by
        // its parent.
        let real = resolve(root).map_err(failed)?;
        for folder in keep_out {
            if is_inside(&real, folder) {
                return Err(format!(
                    "{} is inside {}, where the server never writes. Choose another --state-dir.",
                    root.display(),
                    folder.display()
                ));
            }
        }
        let mut builder = DirBuilder::new();
        builder.recursive(true);
        only_for_me(&mut builder);
        builder.create(&real).map_err(failed)?;
        let root = fs::canonicalize(&real).map_err(failed)?;
        let root = without_prefix(root);
        Ok(Self { root })
    }

    pub fn lock(&self) -> io::Result<Lock> {
        let file = open(
            &self.root.join(LOCK),
            OpenOptions::new().read(true).write(true).create(true),
        )?;
        let deadline = Instant::now() + LOCK_PATIENCE;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Lock(file)),
                Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(20));
                }
                Err(fs::TryLockError::WouldBlock) => {
                    return Err(io::Error::other("another server is writing there"));
                }
                Err(fs::TryLockError::Error(error)) => return Err(error),
            }
        }
    }

    /// Returns the folders of all campaigns, oldest first.
    pub fn campaigns(&self) -> io::Result<Vec<Campaign>> {
        let mut found = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            // `file_type` does not follow links.
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let number = entry.file_name().to_str().and_then(|name| {
                let number = name.strip_prefix(CAMPAIGN)?.parse().ok()?;
                (name == format!("{CAMPAIGN}{number}")).then_some(number)
            });
            found.extend(number.map(Campaign));
        }
        found.sort_unstable();
        Ok(found)
    }

    /// Makes a folder for a new campaign. Call it only with the lock.
    pub fn add_campaign(&self) -> io::Result<Campaign> {
        let last = self.campaigns()?.last().map_or(0, |campaign| campaign.0);
        let next = Campaign(last.checked_add(1).ok_or(io::ErrorKind::StorageFull)?);
        let mut builder = DirBuilder::new();
        only_for_me(&mut builder);
        builder.create(self.path(next))?;
        Ok(next)
    }

    /// Returns the path of a campaign's folder, for a text to the reader.
    pub fn path(&self, campaign: Campaign) -> PathBuf {
        self.root.join(format!("{CAMPAIGN}{}", campaign.0))
    }

    /// Returns the path of `name` in a campaign's folder, which must be a real folder.
    fn file(&self, campaign: Campaign, name: &str) -> io::Result<PathBuf> {
        let folder = self.path(campaign);
        if !fs::symlink_metadata(&folder)?.is_dir() {
            return Err(io::Error::other(format!(
                "{} is not a folder",
                folder.display()
            )));
        }
        Ok(folder.join(name))
    }

    /// Returns the bytes of `name` from `start` on, and how long the file is. Empty if there is no
    /// file. A file that is longer than `most` was not written by a server, and is an error.
    pub fn read_from(
        &self,
        campaign: Campaign,
        name: &str,
        start: u64,
        most: u64,
    ) -> io::Result<(Vec<u8>, u64)> {
        let path = self.file(campaign, name)?;
        let mut file = match open(&path, OpenOptions::new().read(true)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
            file => file?,
        };
        let length = file.metadata()?.len();
        if length > most {
            return Err(io::Error::other(format!(
                "{} is longer than {} MB",
                path.display(),
                most >> 20
            )));
        }
        file.seek(SeekFrom::Start(start.min(length)))?;
        let mut bytes = Vec::new();
        file.take(length.saturating_sub(start))
            .read_to_end(&mut bytes)?;
        Ok((bytes, length))
    }

    /// Adds all `lines` to `name`, or none of them. Call it only with the lock.
    pub fn append(&self, campaign: Campaign, name: &str, lines: &[u8]) -> io::Result<()> {
        let path = self.file(campaign, name)?;
        let mut file = open(&path, OpenOptions::new().append(true).create(true))?;
        let before = file.metadata()?.len();
        let written = file.write_all(lines).and_then(|()| file.sync_data());
        if written.is_err() {
            // A full disk: without this, half a line would stay.
            let _ = cut(&path, before);
        }
        written
    }

    /// Replaces `name` in one step, so that a reader never gets half of it. Call it only with the
    /// lock.
    pub fn replace(&self, campaign: Campaign, name: &str, contents: &[u8]) -> io::Result<()> {
        let new = self.file(campaign, &format!("{name}.new"))?;
        match fs::remove_file(&new) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let mut file = open(&new, OpenOptions::new().write(true).create_new(true))?;
        let written = file.write_all(contents).and_then(|()| file.sync_all());
        drop(file);
        let written = written.and_then(|()| {
            let old = self.file(campaign, name)?;
            // Windows says "access denied" while another program has the old file open.
            patiently(&[ACCESS_DENIED, SHARING_VIOLATION], || {
                fs::rename(&new, &old)
            })
        });
        if written.is_err() {
            let _ = fs::remove_file(&new);
        }
        written
    }
}

/// Shortens a file. Windows does not allow it with the handle that appends.
pub(super) fn cut(path: &Path, length: u64) -> io::Result<()> {
    open(path, OpenOptions::new().write(true))?.set_len(length)
}

/// Returns whether `path`, which may not exist yet, is `folder` or somewhere in it.
///
/// The folders are compared, and not only their names: a Windows drive takes `DATA` and `data` for
/// the same. On Windows it does not notice a folder given by another way to the same drive, such as
/// `\\localhost\C$` or a mapped drive: the standard library does not tell which folder that is.
pub(super) fn is_inside(path: &Path, folder: &Path) -> bool {
    let same = |parent: &Path| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let identity = |path: &Path| fs::metadata(path).ok().map(|m| (m.dev(), m.ino()));
            identity(parent).is_some_and(|parent| Some(parent) == identity(folder))
        }
        #[cfg(not(unix))]
        {
            fs::canonicalize(parent).is_ok_and(|p| fs::canonicalize(folder).is_ok_and(|f| p == f))
        }
    };
    let named_so = |folder: PathBuf| match cfg!(windows) {
        true => {
            let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
            lower(path).starts_with(lower(&folder))
        }
        false => path.starts_with(folder),
    };
    path.ancestors().any(same) || resolve(folder).is_ok_and(named_so)
}

/// Returns `path` as people write it, for a text to the player. On Windows `canonicalize` gives
/// `\\?\C:\...`.
fn without_prefix(path: PathBuf) -> PathBuf {
    let plain = path.to_str().and_then(|text| text.strip_prefix(r"\\?\"));
    match plain.map(PathBuf::from) {
        // The prefix stays on a network path, and on a name that is only possible with it.
        Some(plain) if fs::canonicalize(&plain).is_ok_and(|real| real == path) => plain,
        _ => path,
    }
}

/// Repeats `act` on Windows while it fails with one of `errors`, because another program is in the
/// way. A virus scanner or a search index can hold a new file for some milliseconds.
fn patiently<T>(errors: &[i32], mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let deadline = Instant::now() + FILE_PATIENCE;
    loop {
        match act() {
            Err(error)
                if cfg!(windows)
                    && error.raw_os_error().is_some_and(|e| errors.contains(&e))
                    && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(20));
            }
            done => return done,
        }
    }
}

/// Returns `path` without links. The last parts may not exist yet.
fn resolve(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    match fs::canonicalize(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            // A link to a missing place exists, but a folder would be made behind it.
            if fs::symlink_metadata(&path).is_ok() {
                return Err(io::Error::other(
                    "it is a link to a folder that does not exist",
                ));
            }
            match (path.parent(), path.file_name()) {
                (Some(parent), Some(name)) => Ok(resolve(parent)?.join(name)),
                // Such as a path that ends in "..".
                _ => Err(error),
            }
        }
        real => real,
    }
}

/// Opens an ordinary file that has only one name. Refuses a link. On Windows a second name is not
/// noticed: the standard library does not tell the number of names there.
fn open(path: &Path, options: &mut OpenOptions) -> io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // O_NONBLOCK: a pipe in its place must not stop the server.
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Opens a link itself, which is then no ordinary file.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = patiently(&[SHARING_VIOLATION], || options.open(path))?;
    let found = file.metadata()?;
    if !found.is_file() {
        return Err(io::Error::other(format!(
            "{} is not an ordinary file",
            path.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // The number is 0 if another server has replaced the file since.
        if found.nlink() > 1 {
            return Err(io::Error::other(format!(
                "{} is a hard link",
                path.display()
            )));
        }
    }
    Ok(file)
}

#[cfg_attr(not(unix), expect(unused_variables))]
fn only_for_me(builder: &mut DirBuilder) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
}
