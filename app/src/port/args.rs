//! Command-line option parsing as the CLI configures it, plus the option
//! helpers (`getOpt`, `getListOpt`).

use std::collections::HashMap;

use super::json::strip_space;

const SHORT_NO_VAL: [char; 4] = ['h', 'q', 'r', 'v'];

const LONG_NO_VAL: [&str; 21] = [
    "dry-run",
    "help",
    "version",
    "raw",
    "text",
    "json",
    "refresh",
    "no-cache",
    "advanced",
    "exact-band",
    "exact-release",
    "exact-title",
    "indie-label",
    "value",
    "albums",
    "members",
    "reviews",
    "similar",
    "links",
    "lyrics",
    "plan",
];

pub fn canonical_option_name(key: &str) -> &str {
    match key {
        "h" => "help",
        "f" => "format",
        "o" => "output",
        "s" => "select",
        "l" => "limit",
        "t" => "template",
        "r" => "refresh",
        "q" => "quiet",
        "v" => "verbose",
        other => other,
    }
}

fn normalize_short_arguments(params: &[String]) -> Vec<String> {
    let mut result = Vec::with_capacity(params.len());
    let mut index = 0;
    while index < params.len() {
        let token = &params[index];
        let long_name = match token.as_str() {
            "-f" => Some("--format"),
            "-o" => Some("--output"),
            "-s" => Some("--select"),
            "-l" => Some("--limit"),
            "-t" => Some("--template"),
            _ => None,
        };
        match long_name {
            Some(name) if index + 1 < params.len() && !params[index + 1].starts_with('-') => {
                result.push(format!("{name}={}", params[index + 1]));
                index += 2;
            }
            _ => {
                result.push(token.clone());
                index += 1;
            }
        }
    }
    result
}

fn is_delim(byte: u8) -> bool {
    byte == b'\t' || byte == b' '
}

fn is_separator(byte: u8) -> bool {
    byte == b'=' || byte == b':'
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    Argument,
    LongOption,
    ShortOption,
    End,
}

struct Token {
    kind: TokenKind,
    key: String,
    val: String,
}

struct Parser {
    tokens: Vec<String>,
    idx: usize,
    pos: usize,
    in_short: bool,
}

impl Parser {
    fn new(tokens: Vec<String>) -> Self {
        Parser {
            tokens,
            idx: 0,
            pos: 0,
            in_short: false,
        }
    }

    fn short_no_val(&self, key: &str) -> bool {
        key.chars()
            .next()
            .map(|c| SHORT_NO_VAL.contains(&c))
            .unwrap_or(false)
    }

    fn handle_short(&mut self, cmd: &str, start: usize) -> Token {
        let bytes = cmd.as_bytes();
        let mut i = start;
        let mut key = String::new();
        if i < cmd.len()
            && let Some(c) = cmd[i..].chars().next()
        {
            key.push(c);
            i += c.len_utf8();
        }
        while i < cmd.len() && is_delim(bytes[i]) {
            i += 1;
        }
        let can_take_val = !key.is_empty() && !self.short_no_val(&key);
        if i < cmd.len() && is_separator(bytes[i]) {
            i += 1;
            while i < cmd.len() && is_delim(bytes[i]) {
                i += 1;
            }
            let val = cmd[i..].to_string();
            self.idx += 1;
            self.pos = 0;
            return Token {
                kind: TokenKind::ShortOption,
                key,
                val,
            };
        }
        if can_take_val && i < cmd.len() {
            let val = cmd[i..].to_string();
            self.idx += 1;
            self.pos = 0;
            return Token {
                kind: TokenKind::ShortOption,
                key,
                val,
            };
        }
        self.pos = i;
        if i >= cmd.len() {
            self.idx += 1;
            self.pos = 0;
        } else {
            self.in_short = true;
        }
        Token {
            kind: TokenKind::ShortOption,
            key,
            val: String::new(),
        }
    }

    fn next(&mut self) -> Token {
        loop {
            if self.idx >= self.tokens.len() {
                return Token {
                    kind: TokenKind::End,
                    key: String::new(),
                    val: String::new(),
                };
            }
            let cmd = self.tokens[self.idx].clone();
            let bytes = cmd.as_bytes().to_vec();
            let mut i = self.pos;
            while i < cmd.len() && is_delim(bytes[i]) {
                i += 1;
            }
            self.pos = i;
            if self.in_short {
                self.in_short = false;
                if i < cmd.len() {
                    return self.handle_short(&cmd, i);
                }
                self.idx += 1;
                self.pos = 0;
                continue;
            }
            if i < cmd.len() && bytes[i] == b'-' {
                i += 1;
                if i < cmd.len() && bytes[i] == b'-' {
                    i += 1;
                    let mut key = String::new();
                    while i < cmd.len() && !is_delim(bytes[i]) && !is_separator(bytes[i]) {
                        key.push(bytes[i] as char);
                        i += 1;
                    }
                    while i < cmd.len() && is_delim(bytes[i]) {
                        i += 1;
                    }
                    let mut val = String::new();
                    if i < cmd.len() && is_separator(bytes[i]) {
                        i += 1;
                        while i < cmd.len() && is_delim(bytes[i]) {
                            i += 1;
                        }
                        if i >= cmd.len() && self.idx + 1 < self.tokens.len() {
                            val = self.tokens[self.idx + 1].clone();
                            self.idx += 2;
                            self.pos = 0;
                        } else {
                            val = cmd[i..].to_string();
                            self.idx += 1;
                            self.pos = 0;
                        }
                    } else if !LONG_NO_VAL.contains(&key.as_str())
                        && self.idx + 1 < self.tokens.len()
                    {
                        val = self.tokens[self.idx + 1].clone();
                        self.idx += 2;
                        self.pos = 0;
                    } else if i < cmd.len() {
                        while i < cmd.len() && is_delim(bytes[i]) {
                            i += 1;
                        }
                        self.tokens[self.idx] = cmd[i..].to_string();
                        self.pos = 0;
                    } else {
                        self.idx += 1;
                        self.pos = 0;
                    }
                    return Token {
                        kind: TokenKind::LongOption,
                        key,
                        val,
                    };
                }
                self.pos = i;
                return self.handle_short(&cmd, i);
            }
            self.idx += 1;
            self.pos = 0;
            return Token {
                kind: TokenKind::Argument,
                key: cmd,
                val: String::new(),
            };
        }
    }
}

pub struct Parsed {
    pub command: String,
    pub options: HashMap<String, String>,
    pub positionals: Vec<String>,
}

pub fn parse_arguments(params: &[String]) -> Parsed {
    let mut parser = Parser::new(normalize_short_arguments(params));
    let mut command = String::new();
    let mut positionals: Vec<String> = Vec::new();
    let mut options: HashMap<String, String> = HashMap::new();
    loop {
        let token = parser.next();
        match token.kind {
            TokenKind::End => break,
            TokenKind::Argument => {
                if command.is_empty() {
                    command = token.key;
                } else {
                    positionals.push(token.key);
                }
            }
            TokenKind::LongOption | TokenKind::ShortOption => {
                let name = canonical_option_name(&token.key).to_string();
                let value = if token.val.is_empty() {
                    "true".to_string()
                } else {
                    token.val
                };
                if name == "select"
                    && let Some(existing) = options.get(&name)
                    && !existing.is_empty()
                {
                    let joined = format!("{existing},{value}");
                    options.insert(name, joined);
                    continue;
                }
                options.insert(name, value);
            }
        }
    }
    Parsed {
        command,
        options,
        positionals,
    }
}

pub fn get_opt(options: &HashMap<String, String>, name: &str, fallback: &str) -> String {
    match options.get(name) {
        Some(value) => value.clone(),
        None => fallback.to_string(),
    }
}

pub fn get_list_opt(options: &HashMap<String, String>, name: &str) -> Vec<String> {
    let Some(raw) = options.get(name) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for item in raw.split(',') {
        let value = strip_space(item);
        if !value.is_empty() {
            result.push(value.to_string());
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Parsed {
        let owned: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        parse_arguments(&owned)
    }

    #[test]
    fn short_output_flags_take_the_next_token() {
        let parsed = parse(&["render", "f.json", "-f", "table"]);
        assert_eq!(parsed.command, "render");
        assert_eq!(parsed.positionals, vec!["f.json".to_string()]);
        assert_eq!(parsed.options.get("format"), Some(&"table".to_string()));
    }

    #[test]
    fn short_flag_keeps_a_dash_leading_token() {
        let parsed = parse(&["render", "-f", "-"]);
        assert_eq!(parsed.options.get("format"), Some(&"true".to_string()));
    }

    #[test]
    fn long_options_split_on_equals_and_space() {
        let parsed = parse(&[
            "render",
            "f.json",
            "--format=markdown",
            "--output",
            "out.md",
        ]);
        assert_eq!(parsed.options.get("format"), Some(&"markdown".to_string()));
        assert_eq!(parsed.options.get("output"), Some(&"out.md".to_string()));
        assert_eq!(parsed.positionals, vec!["f.json".to_string()]);
    }

    #[test]
    fn long_no_val_options_do_not_eat_the_next_token() {
        let parsed = parse(&["render", "--dry-run", "f.json"]);
        assert_eq!(parsed.options.get("dry-run"), Some(&"true".to_string()));
        assert_eq!(parsed.positionals, vec!["f.json".to_string()]);
    }

    #[test]
    fn repeated_select_values_join_with_commas() {
        let parsed = parse(&["render", "f.json", "-s", "a", "--select", "b,c"]);
        assert_eq!(parsed.options.get("select"), Some(&"a,b,c".to_string()));
    }

    #[test]
    fn a_lone_dash_is_a_valueless_short_option() {
        let parsed = parse(&["render", "-", "-f", "text"]);
        assert_eq!(parsed.command, "render");
        assert!(parsed.positionals.is_empty());
        assert_eq!(parsed.options.get(""), Some(&"true".to_string()));
        assert_eq!(parsed.options.get("format"), Some(&"text".to_string()));
    }

    #[test]
    fn version_and_help_flags() {
        assert_eq!(
            parse(&["--version"]).options.get("version"),
            Some(&"true".to_string())
        );
        let help = parse(&["--help"]);
        assert!(help.command.is_empty());
        assert_eq!(help.options.get("help"), Some(&"true".to_string()));
    }

    #[test]
    fn first_argument_is_the_command() {
        let parsed = parse(&["frobnicate", "extra"]);
        assert_eq!(parsed.command, "frobnicate");
        assert_eq!(parsed.positionals, vec!["extra".to_string()]);
    }
}
