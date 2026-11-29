//! akhook <agent> hook <name> [--config <file>]   answer one hook call (stdin → stdout)
//! akhook background <agent> --config <file>      run a background function (a job on stdin)
//! akhook init <agent> [--global]                 register akhook with an agent

use std::{path::PathBuf, process::ExitCode};

const USAGE: &str =
    "usage: akhook <agent> hook <name> [--config <file>] | akhook init <agent> [--global]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [agent, "hook", name, rest @ ..] => {
            let config = match rest {
                [] => Ok(None),
                ["--config", path] => Ok(Some(PathBuf::from(path))),
                _ => Err(USAGE.to_owned()),
            };
            config.and_then(|config| akhook_cli::hook::hook(agent, name, config))
        }
        ["init", agent, rest @ ..] if matches!(rest, [] | ["--global"]) => {
            akhook_cli::init::init(agent, !rest.is_empty()).map(|done| {
                println!("{done}");
                0
            })
        }
        ["background", agent, "--config", path] => {
            akhook_cli::background::run(agent, &PathBuf::from(path)).map(|()| 0)
        }
        _ => Err(USAGE.to_owned()),
    };
    match code {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(error) => {
            eprintln!("akhook: {error}");
            ExitCode::FAILURE
        }
    }
}
