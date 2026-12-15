use std::env;
use std::process;

#[derive(Debug, Clone)]
pub struct ImageOptions {
    pub recursive: bool,
    pub force: bool,
    pub missing_only: bool,
    pub logos_only: bool,
    pub photos_only: bool,
    pub clean_logo: bool,
    pub dry_run: bool,
    pub refresh: bool,
    pub no_cache: bool,
    pub logo_background: String,
    pub fuzz: i64,
    pub album_evidence: String,
    pub config_path: String,
    pub metallum_path: String,
    pub paths: Vec<String>,
}

impl Default for ImageOptions {
    fn default() -> Self {
        ImageOptions {
            recursive: false,
            force: false,
            missing_only: true,
            logos_only: false,
            photos_only: false,
            clean_logo: true,
            dry_run: false,
            refresh: false,
            no_cache: false,
            logo_background: "black".to_string(),
            fuzz: 15,
            album_evidence: String::new(),
            config_path: String::new(),
            metallum_path: String::new(),
            paths: Vec::new(),
        }
    }
}

pub fn usage() -> String {
    "Usage:\n  metallum-images PATH [PATH ...] [options]\n\n  PATH may be an artist folder, an album folder, or a recursive library root.\n  Images are stored in Artist/logo.png and Artist/artist.jpg.\n\nOptions:\n  -r, --recursive             discover artist folders below each PATH\n      --missing-only          skip existing outputs (the default)\n      --force                 replace existing outputs\n      --logos-only            fetch and process only logos\n      --photos-only           fetch and process only artist photos\n      --no-clean-logo         keep the downloaded logo source without PNG conversion\n      --dry-run                pass --dry-run to metallum and write no images\n      --refresh                refresh metallum cache entries\n      --no-cache               disable metallum cache reads/writes\n      --config PATH            pass a metallum config file\n      --metallum PATH          path to the shared metallum executable\n      --album TITLE            resolver evidence to use for every target\n      --logo-bg COLOR          ImageMagick logo background: black or white\n      --fuzz N                 ImageMagick logo fuzz percentage (default: 15)\n  -h, --help                  show this help\n  "
        .to_string()
}

pub fn fail(message: &str) -> ! {
    eprintln!("metallum-images: {message}");
    process::exit(2);
}

fn parse_int_option(value: &str, option_name: &str) -> i64 {
    let parsed = value.parse::<i64>().ok().filter(|n| *n >= 0);
    match parsed {
        Some(n) => {
            if n == 0 && option_name == "--fuzz" {
                fail("--fuzz must be greater than zero");
            }
            n
        }
        None => fail(&format!("{option_name} requires a non-negative integer")),
    }
}

pub struct Parser {
    args: Vec<String>,
    index: usize,
    pub key: String,
    pub val: String,
    pub kind: Kind,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Kind {
    End,
    Argument,
    ShortOption,
    LongOption,
}

impl Parser {
    pub fn new(args: Vec<String>) -> Self {
        Parser {
            args,
            index: 0,
            key: String::new(),
            val: String::new(),
            kind: Kind::End,
        }
    }

    fn next(&mut self) -> bool {
        if self.index >= self.args.len() {
            self.kind = Kind::End;
            return false;
        }
        let arg = self.args[self.index].clone();
        self.index += 1;
        if arg == "--" {
            if self.index < self.args.len() {
                self.key = self.args[self.index].clone();
                self.val = String::new();
                self.kind = Kind::Argument;
                self.index += 1;
                return true;
            }
            self.kind = Kind::End;
            return false;
        }
        if let Some(rest) = arg.strip_prefix("--") {
            if rest.is_empty() {
                self.kind = Kind::End;
                return false;
            }
            match rest.split_once('=') {
                Some((key, val)) => {
                    self.key = key.to_string();
                    self.val = val.to_string();
                }
                None => {
                    self.key = rest.to_string();
                    self.val = String::new();
                }
            }
            self.kind = Kind::LongOption;
            return true;
        }
        if arg.len() > 1 && arg.starts_with('-') {
            self.key = arg[1..2].to_string();
            self.val = arg[2..].to_string();
            self.kind = Kind::ShortOption;
            return true;
        }
        self.key = arg;
        self.val = String::new();
        self.kind = Kind::Argument;
        true
    }

    fn option_value(&mut self, option_name: &str) -> String {
        if !self.val.is_empty() {
            return self.val.clone();
        }
        if !self.next() || self.kind != Kind::Argument {
            fail(&format!("{option_name} requires a value"));
        }
        self.key.clone()
    }
}

pub fn parse_options() -> ImageOptions {
    let mut options = ImageOptions::default();
    let mut parser = Parser::new(env::args().skip(1).collect());
    while parser.next() {
        match parser.kind {
            Kind::Argument => options.paths.push(parser.key.clone()),
            Kind::ShortOption | Kind::LongOption => {
                let key = parser.key.to_lowercase();
                match key.as_str() {
                    "h" | "help" => {
                        println!("{}", usage());
                        process::exit(0);
                    }
                    "r" | "recursive" => options.recursive = true,
                    "missing-only" => options.missing_only = true,
                    "force" => {
                        options.force = true;
                        options.missing_only = false;
                    }
                    "logos-only" => options.logos_only = true,
                    "photos-only" => options.photos_only = true,
                    "no-clean-logo" => options.clean_logo = false,
                    "dry-run" => options.dry_run = true,
                    "refresh" => options.refresh = true,
                    "no-cache" => options.no_cache = true,
                    "config" => options.config_path = parser.option_value("--config"),
                    "metallum" => options.metallum_path = parser.option_value("--metallum"),
                    "album" => options.album_evidence = parser.option_value("--album"),
                    "logo-bg" => {
                        options.logo_background = parser.option_value("--logo-bg").to_lowercase()
                    }
                    "fuzz" => {
                        let value = parser.option_value("--fuzz");
                        options.fuzz = parse_int_option(&value, "--fuzz");
                    }
                    _ => fail(&format!("unknown option --{}", parser.key)),
                }
            }
            Kind::End => break,
        }
    }

    if options.paths.is_empty() {
        fail(&format!(
            "provide an artist folder, album folder, or library root\n\n{}",
            usage()
        ));
    }
    if options.logos_only && options.photos_only {
        fail("--logos-only and --photos-only cannot be combined");
    }
    if options.logo_background != "black" && options.logo_background != "white" {
        fail("--logo-bg must be black or white");
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser(args: &[&str]) -> Parser {
        Parser::new(args.iter().map(|arg| arg.to_string()).collect())
    }

    #[test]
    fn splits_long_options() {
        let mut p = parser(&["--fuzz=20", "x"]);
        assert!(p.next());
        assert_eq!(p.key, "fuzz");
        assert_eq!(p.val, "20");
        assert!(p.next());
        assert_eq!(p.kind, Kind::Argument);
        assert_eq!(p.key, "x");
    }

    #[test]
    fn splits_short_options() {
        let mut p = parser(&["-r", "-h"]);
        assert!(p.next());
        assert_eq!(p.key, "r");
        assert_eq!(p.val, "");
        assert!(p.next());
        assert_eq!(p.key, "h");
    }

    #[test]
    fn option_value_falls_through() {
        let mut p = parser(&["--album", "Symbolic", "x"]);
        assert!(p.next());
        assert_eq!(p.option_value("--album"), "Symbolic");
        assert!(p.next());
        assert_eq!(p.key, "x");
    }
}
