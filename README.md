# Terra Invicta campaign advisor

Ask an AI assistant about your Terra Invicta campaign while you play. It only sees what your own faction can see through a read-only view of the game state.

- **A mod** writes what your screens can show you to files, every few seconds.
- **An [MCP](https://modelcontextprotocol.io) server** serves that data, in structured form, to any agent you choose. It is tested with the Claude Code CLI, the Claude desktop app, and Google Antigravity CLI.

You can ask "What should I research next?", "Who should run Control Nation, and where?", "Can I afford another control point?" or "Would they take this trade?". [docs/using.md](docs/using.md) has more details.

This is an unofficial fan project. It is not made or endorsed by Pavonis Interactive or Hooded Horse, and it does not contain any of the game's files.

> **Spoilers:** the source code, [docs/visibility.md](docs/visibility.md) and [docs/decisions.md](docs/decisions.md) name things from late in the game. This page does not.

## What it does not do

- It cannot control the game.
- It cannot see more than you do: the movements or intentions of competing factions remain hidden until you find them.
- The server writes only to its own folder: a history of your campaign, and the notes that you agree on.

## Install

These steps are for the Steam version on Windows. The mod is built for game version 1.0.65.

1. **Back up your saves.** They are normally in `Documents\My Games\TerraInvicta\Saves`, or the same place inside OneDrive. Close the game to ensure these do not change.
2. **Get [Unity Mod Manager](https://github.com/newman55/unity-mod-manager/releases) 0.34.2**, by other authors. Run it, choose Terra Invicta and **DoorstopProxy**, and click Install. [What it adds to your computer](docs/building.md#install).
3. **Download from [Releases](https://github.com/iainmcgin/terra-invicta-advisor/releases)** the two `.zip` files of one release: the
   mod, and the server for `windows-x64`. [Check their integrity](#check-a-download).
4. **Unpack the mod's zip** into `Mods\Enabled` in the game's folder. That gives `Mods\Enabled\TerraInvictaAdvisor` with two files.
   Leave the game's own "use mods" setting as it is: a campaign started with it on is marked as modded for good.
5. **Unpack the server's zip** to any folder, e.g. `C:\Tools`, so that you have `C:\Tools\terra-invicta-advisor.exe`. Tell your agent about it:
   - Claude Code CLI: `claude mcp add --scope user terra-invicta-advisor -- C:\Tools\terra-invicta-advisor.exe`
   - Google Antigravity CLI: `agy mcp add terra-invicta-advisor C:\Tools\terra-invicta-advisor.exe`
   - Claude desktop app: Settings, Developer, Edit Config, then restart the app.

     ```json
     { "mcpServers": { "terra-invicta-advisor": { "command": "C:\\Tools\\terra-invicta-advisor.exe" } } }
     ```

   It finds the game in your Steam libraries. If not, it says so: add `--game-dir` and the game's folder.
6. **Start the game.** **Terra Invicta Advisor** must be in the manager's list (Ctrl+F10), turned on. Load a campaign, wait a few seconds for data to be exported, then ask for a summary of your campaign.

To remove it:

- Delete the mod's folder and the server, and remove the server from your agent's settings.
- Delete the history and notes in `%LOCALAPPDATA%\terra-invicta-advisor`.
- Delete the exported data in `%USERPROFILE%\AppData\LocalLow\Pavonis Interactive\TerraInvicta\TerraInvictaAdvisor`.

[docs/building.md](docs/building.md) has problems and fixes, how to remove the manager too, and the setup with WSL2.

## Check a download

Every file of a release is built and signed by [GitHub Actions](.github/workflows/build.yml) from the source in this repository.
The commands here are for PowerShell. Use the version that you want in place of `0.1.0`.

**With the [GitHub CLI](https://cli.github.com)**, signed in with `gh auth login`, download the mod and the server, and check both:

```powershell
$repo = "iainmcgin/terra-invicta-advisor"
gh release download v0.1.0 --repo $repo --pattern "*-mod-*.zip" --pattern "*-windows-x64.zip"
gh attestation verify terra-invicta-advisor-mod-0.1.0.zip --repo $repo --source-ref refs/tags/v0.1.0
gh attestation verify terra-invicta-advisor-server-0.1.0-windows-x64.zip --repo $repo --source-ref refs/tags/v0.1.0
```

Each check must end without an error.

**With [cosign](https://docs.sigstore.dev/cosign/system_config/installation/)**, download each file and its `.sigstore.json` from
[Releases](https://github.com/iainmcgin/terra-invicta-advisor/releases) into one folder, and run this for each file. It must print `Verified OK`:

```powershell
$file = "terra-invicta-advisor-server-0.1.0-windows-x64.zip"
cosign verify-blob $file --bundle "$file.sigstore.json" `
  --certificate-identity "https://github.com/iainmcgin/terra-invicta-advisor/.github/workflows/build.yml@refs/tags/v0.1.0" `
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

Either check shows that this repository's workflow built exactly that file. It does not mean that Windows knows the program: a
SmartScreen warning is normal.

## Making changes

You need Rust, the .NET SDK that `global.json` names, Python 3, and [`just`](https://just.systems). `just check` runs the tests, and `just --list` shows the other commands. Building uses the installed game and Unity Mod Manager; without them, run `REFS=ref just check`. [docs/building.md](docs/building.md) has the details. [AGENTS.md](AGENTS.md) has the rules for agents, e.g. to never export data that the player cannot see from a view within the game.

## License

[Apache-2.0](LICENSE). Terra Invicta is a trademark of its owner. This project was made with the help of Claude.
