# Build and install from source, with the server in WSL2

Most players do not need this: [README](../README.md) provides instructions to install a pre-built release and verify its integrity.

These steps are for the Steam version on Windows, with the server built using WSL2. **The commands are for bash.** If your terminal uses another shell, such as fish, run `bash` first and stay in it. After installing, make the [first checks](live-checks.md#first-checks-after-installing), about ten minutes, on a copy of a save. To skip building the server, use the one for `linux-x64` from the release, and give it `--data-dir` and `--game-dir` as in step 5 of the install.

**Without the game,** `REFS=ref ./build.sh && ./package.sh` builds the same mod DLL against the stand-ins in [ref/](../ref/README.md). This is what GitHub Actions does.

## Build and check

You need, in WSL2:

- The .NET SDK in exactly the version that `global.json` names, Rust 1.89 or later, Python 3, and a recent [`just`](https://just.systems).
- Terra Invicta, installed. The build only reads its files. Without it, build against `ref/`, as the introduction describes.
- Unity Mod Manager 0.34.2, unpacked in this folder. Run this from the root of this repository:

```sh
mkdir -p .deps/umm
curl -L -o .deps/umm/UnityModManagerInstaller.zip https://github.com/newman55/unity-mod-manager/releases/download/0.34.2/UnityModManagerInstaller.zip
echo "b3e2c50a4a5e242b00d34cbc447eb1a715a815cd015d7757e670c51e54aa0f15  .deps/umm/UnityModManagerInstaller.zip" | sha256sum -c
python3 -m zipfile -e .deps/umm/UnityModManagerInstaller.zip .deps/umm
```

If the third command does not print `OK`, stop: it is not the file this was written for.

If the game is not in `C:\Program Files (x86)\Steam`, run `export TI_ROOT="/mnt/<drive>/<path to>/Terra Invicta"` first.

```sh
just check
just package
cargo build --release --manifest-path server/Cargo.toml
```

- `just check` runs all the tests, except the few that read the installed game's files: `just check-game` runs those. `just check-join` runs only the one in which the server loads
  files written by the mod's code.
- `just package` puts the mod in `build/package/TerraInvictaAdvisor`. It does not install the mod.
- The last command builds the server.
- The licenses of the libraries in the server go with a copy that is given to others:
  `cd server && cargo about generate --locked --fail about.hbs -o ../build/THIRD_PARTY.txt`, with
  [cargo-about](https://github.com/EmbarkStudios/cargo-about) 0.9.3. It stops at a license that `server/about.toml` does not
  allow. Rust's own is `share/doc/rust/COPYRIGHT-library.html` in the folder that `rustc --print sysroot` prints.

## Install

Run the commands from the root of this repository. Set these first, in the same terminal, with
your own Windows user name. In a new terminal, set them again.

```sh
WINUSER="<your Windows user>"
GAME="/mnt/c/Program Files (x86)/Steam/steamapps/common/Terra Invicta"
DATA="/mnt/c/Users/$WINUSER/AppData/LocalLow/Pavonis Interactive/TerraInvicta/TerraInvictaAdvisor"
ls -d "$GAME" "/mnt/c/Users/$WINUSER"
```

The last command must print both folders. If it reports an error, correct the first two lines.

**1. Save, and close the game.**

**2. Back up your saves.** They are in `Documents\My Games\TerraInvicta\Saves`. Windows may keep
Documents inside OneDrive, so find the folder first:

```sh
ls -d "/mnt/c/Users/$WINUSER/"{,OneDrive/}Documents/"My Games/TerraInvicta/Saves" 2>/dev/null
```

If there is no output, the game possibly saves elsewhere. Do not go on without a backup. If it prints two,
use the one with your newest saves. Put it in the first line here:

```sh
SAVES="<the folder it printed>"
BACKUP="$HOME/terra-invicta-saves-$(date +%Y-%m-%d-%H%M%S)"
[ ! -e "$BACKUP" ] && cp -a -T "${SAVES:?}" "$BACKUP" && diff -r "$SAVES" "$BACKUP" && echo "Backup is good: $BACKUP" || echo "NO GOOD BACKUP"
ls -l "$BACKUP"
```

Go on only if it says "Backup is good" and the list has your saves. **Write down the folder's name**:
you need it to restore. Each backup gets a new folder.

**3. Install Unity Mod Manager 0.34.2 into the game.** Copy it to a Windows folder outside the game:

```sh
cp -r -T .deps/umm/UnityModManagerInstaller "/mnt/c/Users/${WINUSER:?}/Downloads/UnityModManagerInstaller"
```

In Windows, open that folder and run `UnityModManager.exe`. If a green button says
"Download" and a version number, do not click it: these steps are for 0.34.2.
Choose **Terra Invicta**, check the game folder, choose **DoorstopProxy**, and click **Install**.

With DoorstopProxy it leaves the game's own files as they are. It adds these to the game folder:

| Added | What it is |
|---|---|
| `winhttp.dll` | Loads the manager when the game starts, in place of the Windows file of that name |
| `doorstop_config.ini` | Tells `winhttp.dll` what to load |
| `TerraInvicta_Data\Managed\UnityModManager\` | A new folder with the seven files below |
| `UnityModManager.dll`, `UnityModManager.xml` | The manager and its documentation |
| `0Harmony.dll`, `dnlib.dll` | Libraries that the manager uses |
| `Config.xml` | The manager's settings for this game |
| `Params.xml`, `Log.txt` | Its own settings and log. They appear when the game runs |

It also makes `Mods\Enabled` if that is missing, and briefly makes an empty file in `Managed` to
test that it can write there.

Outside the game folder:

- **Files:** its settings in `%LocalAppData%\UnityModManagerNet\Params.xml`, and a log beside
  `UnityModManager.exe`.
- **Registry:** the key `HKEY_CURRENT_USER\Software\UnityModManager`, with the values `ExePath` and
  `Path`, which say where you unpacked it.
- **Network:** each time you start `UnityModManager.exe`, it pings 8.8.8.8 to see whether it is online,
  then fetches a file from raw.githubusercontent.com that names the newest version. In the game it
  pings 8.8.8.8 about once a day. It then asks for updates to mods that give an address. This mod does not give one.
- **Firewall:** under "Reset firewall rules" are two buttons that delete Windows Firewall rules, for the
  game and for the manager. They act only if you click them. Do not.

Do not choose **Assembly**. That method rewrites one of the game's own files,
`TerraInvicta_Data\Managed\UnityEngine.UIModule.dll`, and keeps the original beside it as
`UnityEngine.UIModule.dll.original_`.

This list comes from the manager's source code for version 0.34.2, not from watching an install.
Check it yourself afterwards:

```sh
ls "${GAME:?}" "$GAME/TerraInvicta_Data/Managed/UnityModManager"
```

**4. Copy the mod into the game.**

```sh
cp -r -T build/package/TerraInvictaAdvisor "${GAME:?}/Mods/Enabled/TerraInvictaAdvisor"
ls "${GAME:?}/Mods/Enabled/TerraInvictaAdvisor"
```

The folder must hold `ModInfo.json` and `TerraInvictaAdvisor.dll`, and nothing else the first time. When the game runs, the manager
adds a copy of the DLL whose name ends in `.cache`.

Install the mod and the server from the same commit: an older server can refuse the files of a newer mod.

Leave the game's own **use mods** setting as it is. This mod does not need it, and a campaign
started with it on is marked as modded for good.

**5. Register the server** with Claude Code:

```sh
SERVER="$PWD/server/target/release/terra-invicta-advisor"
ls "$SERVER" && claude mcp add --scope user terra-invicta-advisor -- "$SERVER" --data-dir "${DATA:?}" --game-dir "${GAME:?}"
```

It runs from this folder, so do not move or delete the folder. After a rebuild, restart Claude Code.

The server keeps a history of each campaign, and the notes, in `~/.local/share/terra-invicta-advisor`
(or in `$XDG_DATA_HOME`). It writes nowhere else. For another folder, add `--state-dir` and its path to
the command. The server refuses a folder inside the game's or the mod's.

**Without WSL2** the server runs as a Windows program, as in the [README](../README.md#install). For other places than the
usual ones add `--data-dir` and `--game-dir`, without a `\` at the end. The history is then in
`%LOCALAPPDATA%\terra-invicta-advisor`. It is not the one that the server in WSL2 keeps: to go on with that, close the
assistant and copy the folder. Do not run both on one folder.

**6. Start the game and check that the mod loaded.** The manager's window opens at the start, and
**Ctrl+F10** opens it again. **Terra Invicta Advisor** must be in the list, turned on. Load a campaign,
wait 10 seconds, and open the mod's settings in that window: "Last write" shows a time and
"Last error" shows `none`. Then:

```sh
ls -l "${DATA:?}"
```

`snapshot.dat`, `screen.dat` and `log.dat` are there. `odds.dat` appears in the next mission phase. Start Claude Code and ask
for a campaign summary.

## If something is wrong

- **"Paused. If this lasts, restart the game to resume."** in the mod's settings: it has waited 5
  minutes for the game. This can happen after you load a save while the game plans the other
  factions' missions. It also happens if the mod was off when you loaded the campaign, and you turn it
  on after a mission phase has begun. Restart the game with the mod on.
- **The answers are stale.** The game is closed, no campaign is loaded, or the mod is paused.
- **No mission odds.** They need a mission phase, with the mod on since before it began. They wait while the
  other factions plan, while a trade or another decision waits for you, and until the game has brought your
  own incomes up to date. If they do not come, assign a mission that costs something, or wait for the next
  day in the game. See also [Known limits](using.md#known-limits).
- **The mod is not in the list.** Read `TerraInvicta_Data\Managed\UnityModManager\Log.txt` in the
  game folder. If there is no such file, the manager did not start: check that `winhttp.dll` is there.
- **After a game update,** build again, then run `python3 tools/trait_conditions.py`,
  `.deps/il/bin/python tools/check_game_names.py`, `just check-refs` and `just check-game` before you play with the mod on.
  [tools/README.md](../tools/README.md) says what the first two need and what they tell.

## Remove everything

To turn the mod off for now, use its switch in the manager's window.

1. Close the game. In bash, set the three variables from "Install" again.
2. Remove the mod: in Windows, delete the folder `Mods\Enabled\TerraInvictaAdvisor` in the game folder.
3. Remove the manager: run `UnityModManager.exe`, choose Terra Invicta, and click **Uninstall**. It
   leaves `Params.xml` and `Log.txt`, so delete the folder `TerraInvicta_Data\Managed\UnityModManager`.
4. Check the game's own files: in Steam, right-click Terra Invicta, then **Properties**,
   **Installed Files**, **Verify integrity of game files**. This repairs changed files. It does
   not remove added ones, so do step 3 as well.
5. Unregister the server: `claude mcp remove --scope user terra-invicta-advisor`
6. Delete what is left outside the game folder:
   - the folders `%LocalAppData%\UnityModManagerNet` and
     `%UserProfile%\AppData\LocalLow\Pavonis Interactive\TerraInvicta\TerraInvictaAdvisor`
   - `~/.local/share/terra-invicta-advisor` in WSL2, and `%LocalAppData%\terra-invicta-advisor` if you used the server for
     Windows: the history and the notes of your campaigns
   - `UnityModManagerInstaller` in Downloads
   - the key `HKEY_CURRENT_USER\Software\UnityModManager`, in the Windows program Registry Editor.
     Skip this if you use the manager for another game.
7. Check. Each line of this must end in "No such file or directory":

   ```sh
   ls -d "${GAME:?}/winhttp.dll" "$GAME/doorstop_config.ini" "$GAME/TerraInvicta_Data/Managed/UnityModManager" \
       "$GAME/Mods/Enabled/TerraInvictaAdvisor" "${DATA:?}" "/mnt/c/Users/${WINUSER:?}/AppData/Local/UnityModManagerNet"
   ```

Keep the backup of your saves until you have played on without trouble. Then delete that folder too.

## Restore your saves

Removing the mod does not touch your saves. Restore them only if something is wrong with them.

1. Close the game. In bash, set `SAVES` as in step 2 of the install, and `BACKUP` to the **exact
   folder you wrote down**, not a new one. `ls -d ~/terra-invicta-saves-*` lists them.

   ```sh
   SAVES="<the Saves folder>"
   BACKUP="<the backup folder you wrote down>"
   ls -l "${BACKUP:?}" "${SAVES:?}"
   ```

2. Compare the dates. A save made since the backup may be one you want. This keeps a copy of
   everything there is now:

   ```sh
   NEWER="$HOME/terra-invicta-saves-before-restore-$(date +%Y-%m-%d-%H%M%S)"
   [ ! -e "$NEWER" ] && cp -a -T "${SAVES:?}" "$NEWER" && diff -r "$SAVES" "$NEWER" && echo "Kept: $NEWER" || echo "NOT KEPT"
   ```

3. Only if it says "Kept", restore. This replaces saves of the same name, and leaves the others:

   ```sh
   if [ -d "${BACKUP:?}" ] && [ -d "${SAVES:?}" ] && cp -a -T "$BACKUP" "$SAVES"; then
       diff -r "$BACKUP" "$SAVES"; echo "Copied from $BACKUP"
   else
       echo "NOT RESTORED"
   fi
   ```

   It must end with "Copied from" and your backup folder. Lines that begin with "Only in" and the Saves
   folder are saves that the backup does not have. Any other line means that the restore failed.

4. Start the game. Steam may say that these files differ from its cloud copy. Choose the files on this
   computer.
