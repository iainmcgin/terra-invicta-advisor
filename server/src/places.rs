//! Where the folders usually are, if the command line does not say it.
//!
//! Those of the game and the mod are known for the Steam version on Windows only. Elsewhere, such
//! as in WSL2, there is no usual place, and both must be given.

use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

/// Returns where the server keeps its history: `%LOCALAPPDATA%\terra-invicta-advisor` on Windows,
/// else `$XDG_DATA_HOME/terra-invicta-advisor` or the same in `~/.local/share`. A variable with a
/// relative path is ignored. `None` if the home folder has no absolute path either.
pub fn state_folder() -> Option<PathBuf> {
    let data = if cfg!(windows) {
        absolute("LOCALAPPDATA").or_else(|| Some(app_data()?.join("Local")))?
    } else {
        // The XDG specification says to ignore a relative path.
        absolute("XDG_DATA_HOME").or_else(|| Some(absolute("HOME")?.join(".local/share")))?
    };
    Some(data.join("terra-invicta-advisor"))
}

/// Returns the folder in which the mod writes, or `None` if there is no usual place. The folder may
/// not be there yet: the mod makes it when the first campaign is loaded.
pub fn data_folder() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    // Unity's `persistentDataPath`. `LocalLow` has no variable of its own.
    let parts = [
        "LocalLow",
        "Pavonis Interactive",
        "TerraInvicta",
        "TerraInvictaAdvisor",
    ];
    Some(app_data()?.join(parts.iter().collect::<PathBuf>()))
}

/// Returns the game's folder in a Steam library, on Windows. `Ok(None)` on other systems, which
/// have no usual place.
///
/// # Errors
///
/// Returns a text that asks for `--game-dir` if no Steam library has the game.
pub fn game_folder() -> Result<Option<PathBuf>, String> {
    if cfg!(windows) {
        game_in(&program_folders(|name| env::var_os(name))).map(Some)
    } else {
        Ok(None)
    }
}

fn absolute(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(env::var_os(name)?);
    path.is_absolute().then_some(path)
}

/// Returns the `AppData` folder on Windows. Without `USERPROFILE`, `home_dir` asks Windows.
fn app_data() -> Option<PathBuf> {
    let user = env::home_dir().filter(|user| user.is_absolute())?;
    Some(user.join("AppData"))
}

/// Returns where Windows has its programs. Steam is in the folder for 32-bit programs, but many MCP
/// clients pass on only a few variables, and `ProgramFiles(x86)` is not among them.
fn program_folders(variable: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let variable = |name| variable(name).filter(|value| !value.is_empty());
    let with = |start: &OsString, end: &str| {
        let mut path = start.clone();
        path.push(end);
        path
    };
    let programs = variable("ProgramFiles");
    let drives = [variable("SystemDrive"), Some("C:".into())];
    let drives = drives.iter().flatten();
    let folders = [
        variable("ProgramFiles(x86)"),
        programs.as_ref().map(|programs| with(programs, " (x86)")),
        programs.clone(),
    ];
    let mut folders: Vec<PathBuf> = folders.into_iter().flatten().map(PathBuf::from).collect();
    folders.extend(drives.map(|drive| with(drive, r"\Program Files (x86)").into()));
    folders
}

/// Finds the game in one of Steam's libraries. Steam itself is looked for in these folders only.
fn game_in(programs: &[PathBuf]) -> Result<PathBuf, String> {
    let steam: Vec<PathBuf> = programs.iter().map(|p| p.join("Steam")).collect();
    let mut libraries = steam.clone();
    for steam in &steam {
        let list = steam.join("steamapps").join("libraryfolders.vdf");
        let list = std::fs::read(list).unwrap_or_default();
        libraries.extend(steam_libraries(&String::from_utf8_lossy(&list)));
    }
    let game = |library: &PathBuf| {
        let common = library.join("steamapps").join("common");
        common.join("Terra Invicta")
    };
    let is_there = |game: &PathBuf| game.join("TerraInvicta_Data").is_dir();
    libraries.iter().map(game).find(is_there).ok_or_else(|| {
        "Terra Invicta was not found in a Steam library. Pass --game-dir with the folder it is \
         installed in."
            .to_string()
    })
}

/// Returns the folders in `libraryfolders.vdf`, which has lines such as `"path"  "D:\\Games"`.
fn steam_libraries(list: &str) -> Vec<PathBuf> {
    let path = |line: &str| {
        let value = line.trim().strip_prefix("\"path\"")?.trim();
        let value = value.strip_prefix('"')?.strip_suffix('"')?;
        Some(PathBuf::from(value.replace("\\\\", "\\")))
    };
    list.lines().filter_map(path).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// The variables that the MCP SDK for TypeScript passes on have no `ProgramFiles(x86)`.
    #[test]
    fn the_folder_of_32_bit_programs_is_known_without_its_variable() {
        let folders = |set: &[(&str, &str)]| {
            let value = |name: &str| set.iter().find(|(n, _)| *n == name).map(|(_, v)| v.into());
            program_folders(value)
        };
        let usual = PathBuf::from(r"C:\Program Files (x86)");
        assert_eq!(folders(&[])[0], usual);
        assert_eq!(folders(&[("ProgramFiles", "")])[0], usual);
        let found = folders(&[("ProgramFiles", r"D:\Program Files")]);
        assert_eq!(found[0], PathBuf::from(r"D:\Program Files (x86)"));
        let found = folders(&[("SystemDrive", "E:")]);
        assert_eq!(found[0], PathBuf::from(r"E:\Program Files (x86)"));
        let found = folders(&[("ProgramFiles(x86)", r"F:\x86"), ("SystemDrive", "E:")]);
        assert_eq!(found[0], PathBuf::from(r"F:\x86"));
    }

    #[test]
    fn the_game_is_found_beside_steam_or_in_another_library() {
        let programs = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let find = || game_in(&[programs.path().to_path_buf()]);
        let said = find().expect_err("no game");
        assert!(said.contains("--game-dir"), "{said}");

        let steam = programs.path().join("Steam/steamapps");
        fs::create_dir_all(&steam).unwrap();
        let path = other.path().display().to_string().replace('\\', "\\\\");
        let list = format!(
            "\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{path}\"\n\t}}\n}}\n"
        );
        fs::write(steam.join("libraryfolders.vdf"), list).unwrap();
        let game = other.path().join("steamapps/common/Terra Invicta");
        // An uninstalled game can leave its folder.
        fs::create_dir_all(&game).unwrap();
        assert!(find().is_err());
        fs::create_dir_all(game.join("TerraInvicta_Data")).unwrap();
        assert_eq!(find(), Ok(game));

        let beside = steam.join("common/Terra Invicta");
        fs::create_dir_all(beside.join("TerraInvicta_Data")).unwrap();
        assert_eq!(find(), Ok(beside));
    }

    #[test]
    fn the_libraries_of_steam_are_read_as_it_writes_them() {
        let list = "\t\t\"path\"\t\t\"D:\\\\Steam Games\"\n\t\t\"label\"\t\t\"\"\n\t\t\"path\"\t\t\"E:\\\\\"\n";
        let expected = ["D:\\Steam Games", "E:\\"].map(PathBuf::from);
        assert_eq!(steam_libraries(list), expected);
        assert_eq!(steam_libraries("\"path\""), Vec::<PathBuf>::new());
    }
}
