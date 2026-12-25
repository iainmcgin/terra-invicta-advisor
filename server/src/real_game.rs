//! Where the tests that need the installed game find its files. They only read them.

use std::path::PathBuf;

/// `TI_ROOT` is the game's folder, as for `build.sh`.
pub(crate) fn templates() -> PathBuf {
    let usual = if cfg!(windows) {
        r"C:\Program Files (x86)\Steam\steamapps\common\Terra Invicta"
    } else {
        "/mnt/c/Program Files (x86)/Steam/steamapps/common/Terra Invicta"
    };
    let game = std::env::var_os("TI_ROOT").unwrap_or_else(|| usual.into());
    PathBuf::from(game).join("TerraInvicta_Data/StreamingAssets/Templates")
}
