//! Command dispatch.

use std::process::ExitCode;

use super::args::parse_arguments;
use super::commands::run_command;
use super::output::{error_envelope, write_stderr, write_stdout};
use super::types::SCHEMA_VERSION;
use super::usage::print_usage;

const KNOWN_COMMANDS: [&str; 40] = [
    "inventory",
    "genres",
    "config",
    "render",
    "collect",
    "dataset",
    "template",
    "pack",
    "http",
    "diff",
    "schema",
    "capabilities",
    "actions",
    "watch",
    "query",
    "expand",
    "join",
    "parse",
    "validate",
    "fetch",
    "get",
    "search",
    "resolve",
    "band",
    "album",
    "label",
    "member",
    "everything",
    "discography",
    "lyrics",
    "media",
    "reviews",
    "similar",
    "links",
    "roster",
    "genre-browse",
    "crawl",
    "export",
    "resume",
    "audit",
];

/// Entry point: parses argv and runs the command.
/// Arguments that are not UTF-8 are read lossily.
pub fn run(argv: &[String]) -> ExitCode {
    let parsed = parse_arguments(argv);

    if parsed.options.contains_key("version") {
        write_stdout(
            format!(
                "metallum-rs {} / schema {SCHEMA_VERSION}\n",
                env!("CARGO_PKG_VERSION")
            )
            .as_bytes(),
        );
        return ExitCode::SUCCESS;
    }
    if parsed.command.is_empty() || parsed.options.contains_key("help") {
        print_usage();
        return ExitCode::SUCCESS;
    }
    if !KNOWN_COMMANDS.contains(&parsed.command.as_str()) {
        print_usage();
        return ExitCode::from(2);
    }
    match run_command(&parsed) {
        Ok(code) => ExitCode::from(code as u8),
        Err(message) => {
            let envelope = error_envelope(&parsed.command, &message);
            write_stderr(&envelope);
            ExitCode::from(2)
        }
    }
}
