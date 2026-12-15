//! `band`, `album`, `label` and `member` branches: one entity per
//! invocation, resolved by URL or name, rendered by `emitResult`.

use std::collections::HashMap;

use super::commands::configured;
use super::entity_service::entity_from_identifier;
use super::fetch::Fetcher;
use super::output::emit_result;

/// `band|album|label|member URL|NAME`.
pub fn run_entity(
    command: &str,
    positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.is_empty() {
        return Err(format!("{command} requires URL or NAME"));
    }
    let mut fetcher = Fetcher::new(configured(options)?);
    let value = entity_from_identifier(&mut fetcher, command, &positionals[0], options)?;
    emit_result(&value, options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entity_command_needs_an_identifier() {
        for command in ["band", "album", "label", "member"] {
            assert_eq!(
                run_entity(command, &[], &HashMap::new()),
                Err(format!("{command} requires URL or NAME"))
            );
        }
    }
}
