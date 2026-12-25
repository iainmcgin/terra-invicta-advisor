//! The advisor's MCP server, on stdio. Stdout carries only MCP messages.

use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use advisor_server::history::History;
use advisor_server::places;
use advisor_server::store::Store;
use advisor_server::templates::Templates;
use advisor_server::tools::Advisor;
use rmcp::service::{QuitReason, ServerInitializeError};
use rmcp::{ServiceExt, transport};
use tracing_subscriber::filter::LevelFilter;

const USAGE: &str =
    "Usage: terra-invicta-advisor --data-dir <path> --game-dir <path> [--state-dir <path>]

  --data-dir  the folder the mod writes its .dat files to
  --game-dir  the folder Terra Invicta is installed in
  --state-dir the folder this server keeps its history and notes in

On Windows each can be left out, for the usual place:
  --data-dir  %USERPROFILE%\\AppData\\LocalLow\\Pavonis Interactive\\TerraInvicta\\TerraInvictaAdvisor
  --game-dir  Terra Invicta in a library of Steam
  --state-dir %LOCALAPPDATA%\\terra-invicta-advisor
Elsewhere only --state-dir can, for $XDG_DATA_HOME/terra-invicta-advisor or
~/.local/share/terra-invicta-advisor";

/// The folders to use.
struct Folders {
    data: PathBuf,
    game: PathBuf,
    state: Option<PathBuf>,
}

/// Returns the folders of the command line, or the usual ones. The error says what to print.
fn folders(args: impl Iterator<Item = OsString>) -> Result<Folders, String> {
    let (data, game, state) = given(args).ok_or(USAGE)?;
    let data = data.or_else(places::data_folder).ok_or(USAGE)?;
    let game = match game {
        Some(game) => game,
        None => places::game_folder()?.ok_or(USAGE)?,
    };
    let state = state.or_else(places::state_folder);
    Ok(Folders { data, game, state })
}

type Given = (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>);

/// Returns the data, game and state folders, or `None` if the command line is not right.
fn given(mut args: impl Iterator<Item = OsString>) -> Option<Given> {
    let (mut data, mut game, mut state) = (None, None, None);
    while let Some(flag) = args.next() {
        let folder = match flag.to_str()? {
            "--data-dir" => &mut data,
            "--game-dir" => &mut game,
            "--state-dir" => &mut state,
            _ => return None,
        };
        if folder.replace(PathBuf::from(args.next()?)).is_some() {
            return None;
        }
    }
    Some((data, game, state))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    if env::args_os().any(|argument| argument == "--help" || argument == "-h") {
        // Nobody may be reading it, and `println!` would panic.
        let _ = writeln!(io::stdout(), "{USAGE}");
        return ExitCode::SUCCESS;
    }
    let folders = match folders(env::args_os().skip(1)) {
        Ok(folders) => folders,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::from(2);
        }
    };
    // `rmcp` reports its failures only through `tracing`.
    tracing_subscriber::fmt()
        .with_max_level(LevelFilter::ERROR)
        .with_writer(io::stderr)
        // Otherwise a failed write to a closed stderr falls back on `eprintln!`,
        // which panics.
        .log_internal_errors(false)
        .init();
    let keep_out = [folders.data.clone(), folders.game.clone()];
    let history = Arc::new(History::new(folders.state.as_deref(), &keep_out));
    let store = Store {
        data_dir: folders.data,
    };
    history.watch(store.clone());
    let templates = Templates {
        dir: folders
            .game
            .join("TerraInvicta_Data/StreamingAssets/Templates"),
    };
    let advisor = Advisor::new(store, templates, Arc::clone(&history));
    let server = match advisor.serve(transport::stdio()).await {
        Ok(server) => server,
        // The client left before the handshake.
        Err(ServerInitializeError::ConnectionClosed(_)) => return ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("The MCP handshake failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    let quit = server.waiting().await;
    history.stop();
    match quit {
        Ok(QuitReason::Closed | QuitReason::Cancelled) => ExitCode::SUCCESS,
        reason => {
            eprintln!("The server stopped: {reason:?}");
            ExitCode::FAILURE
        }
    }
}
