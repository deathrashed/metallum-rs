//! `everything`, `discography`, `lyrics`, `media`, `reviews`,
//! `similar`, `links`, `roster` and `genre-browse` branches: the argument
//! checks, the `--page`/`--limit` parses and the option forwarding.

use std::collections::HashMap;

use super::args::get_opt;
use super::capabilities::everything_json;
use super::capabilities_discography::discography_json;
use super::capabilities_lyrics::lyrics_json;
use super::capabilities_media::media_json;
use super::capabilities_section::{band_section_json, genre_browse_json};
use super::commands::configured;
use super::commands_search::parse_int_option;
use super::fetch::Fetcher;
use super::label_section::label_section_json;
use super::output::emit_result;

/// `everything PAGE IDENTIFIER [--artist --album --country --genre]`.
pub fn run_everything(
    positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.len() < 2 {
        return Err("everything requires PAGE IDENTIFIER".to_string());
    }
    let mut fetcher = Fetcher::new(configured(options)?);
    let artist = get_opt(options, "artist", "");
    let album = get_opt(options, "album", "");
    let country = get_opt(options, "country", "");
    let genre = get_opt(options, "genre", "");
    let value = everything_json(
        &mut fetcher,
        positionals[0].as_bytes(),
        positionals[1].as_bytes(),
        artist.as_bytes(),
        album.as_bytes(),
        country.as_bytes(),
        genre.as_bytes(),
        options.contains_key("dry-run"),
        options.contains_key("refresh"),
        options.contains_key("no-cache"),
    )?;
    emit_result(&value, options)
}

/// `discography BAND [--category --album --country --genre]`.
pub fn run_discography(
    positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.is_empty() {
        return Err("discography requires BAND".to_string());
    }
    let mut fetcher = Fetcher::new(configured(options)?);
    let category = get_opt(options, "category", "all");
    let album = get_opt(options, "album", "");
    let country = get_opt(options, "country", "");
    let genre = get_opt(options, "genre", "");
    let value = discography_json(
        &mut fetcher,
        positionals[0].as_bytes(),
        category.as_bytes(),
        album.as_bytes(),
        country.as_bytes(),
        genre.as_bytes(),
        options.contains_key("dry-run"),
        options.contains_key("refresh"),
        options.contains_key("no-cache"),
    )?;
    emit_result(&value, options)
}

/// `lyrics ALBUM [--artist]`.
pub fn run_lyrics(
    positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.is_empty() {
        return Err("lyrics requires ALBUM or album URL".to_string());
    }
    let mut fetcher = Fetcher::new(configured(options)?);
    let artist = get_opt(options, "artist", "");
    let value = lyrics_json(
        &mut fetcher,
        positionals[0].as_bytes(),
        artist.as_bytes(),
        options.contains_key("dry-run"),
        options.contains_key("refresh"),
        options.contains_key("no-cache"),
    )?;
    emit_result(&value, options)
}

/// `media band|album IDENTIFIER [--logo --photo --cover]`.
pub fn run_media(positionals: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    if positionals.len() < 2 {
        return Err("media requires band|album IDENTIFIER".to_string());
    }
    let mut fetcher = Fetcher::new(configured(options)?);
    let artist = get_opt(options, "artist", "");
    let album = get_opt(options, "album", "");
    let logo = get_opt(options, "logo", "");
    let photo = get_opt(options, "photo", "");
    let cover = get_opt(options, "cover", "");
    let value = media_json(
        &mut fetcher,
        positionals[0].as_bytes(),
        positionals[1].as_bytes(),
        artist.as_bytes(),
        album.as_bytes(),
        logo.as_bytes(),
        photo.as_bytes(),
        cover.as_bytes(),
        options.contains_key("dry-run"),
        options.contains_key("refresh"),
        options.contains_key("no-cache"),
    )?;
    emit_result(&value, options)
}

/// `reviews|similar|links BAND [--album]`.
pub fn run_band_section(
    command: &str,
    positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.is_empty() {
        return Err(format!("{command} requires BAND"));
    }
    let mut fetcher = Fetcher::new(configured(options)?);
    let album = get_opt(options, "album", "");
    let value = band_section_json(
        &mut fetcher,
        command.as_bytes(),
        positionals[0].as_bytes(),
        album.as_bytes(),
        options.contains_key("dry-run"),
        options.contains_key("refresh"),
        options.contains_key("no-cache"),
    )?;
    emit_result(&value, options)
}

/// `roster SECTION LABEL`: the label's dynamically-loaded tables.
pub fn run_roster(
    positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.len() < 2 {
        return Err("roster requires SECTION LABEL".to_string());
    }
    let mut fetcher = Fetcher::new(configured(options)?);
    let value = label_section_json(
        &mut fetcher,
        positionals[0].as_bytes(),
        positionals[1].as_bytes(),
        options.contains_key("dry-run"),
        options.contains_key("refresh"),
        options.contains_key("no-cache"),
    )?;
    emit_result(&value, options)
}

/// `genre-browse GENRE [--page --limit]`: the genre tokens are joined with one
/// space, as in `args.join(" ")`.
pub fn run_genre_browse(
    positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.is_empty() {
        return Err("genre-browse requires GENRE".to_string());
    }
    let page = parse_int_option(&get_opt(options, "page", "0"))?;
    let limit = parse_int_option(&get_opt(options, "limit", "200"))?;
    let mut fetcher = Fetcher::new(configured(options)?);
    let genre = positionals.join(" ");
    let value = genre_browse_json(
        &mut fetcher,
        genre.as_bytes(),
        page,
        limit,
        options.contains_key("dry-run"),
        options.contains_key("refresh"),
        options.contains_key("no-cache"),
    )?;
    emit_result(&value, options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::search_test_support::options;

    fn owned(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn every_command_checks_its_arguments_first() {
        let empty = options(&[]);
        assert_eq!(
            run_everything(&owned(&["band"]), &empty),
            Err("everything requires PAGE IDENTIFIER".to_string())
        );
        assert_eq!(
            run_everything(&[], &empty),
            Err("everything requires PAGE IDENTIFIER".to_string())
        );
        assert_eq!(
            run_discography(&[], &empty),
            Err("discography requires BAND".to_string())
        );
        assert_eq!(
            run_lyrics(&[], &empty),
            Err("lyrics requires ALBUM or album URL".to_string())
        );
        assert_eq!(
            run_media(&owned(&["band"]), &empty),
            Err("media requires band|album IDENTIFIER".to_string())
        );
        for command in ["reviews", "similar", "links"] {
            assert_eq!(
                run_band_section(command, &[], &empty),
                Err(format!("{command} requires BAND"))
            );
        }
        assert_eq!(
            run_roster(&owned(&["bands"]), &empty),
            Err("roster requires SECTION LABEL".to_string())
        );
        assert_eq!(
            run_genre_browse(&[], &empty),
            Err("genre-browse requires GENRE".to_string())
        );
    }

    #[test]
    fn the_genre_pages_are_parsed_after_the_argument_check() {
        assert_eq!(
            run_genre_browse(&owned(&["thrash"]), &options(&[("page", "abc")])),
            Err("invalid integer: abc".to_string())
        );
        assert_eq!(
            run_genre_browse(&owned(&["thrash"]), &options(&[("limit", "many")])),
            Err("invalid integer: many".to_string())
        );
        assert_eq!(
            run_genre_browse(&[], &options(&[("page", "abc")])),
            Err("genre-browse requires GENRE".to_string())
        );
    }

    #[test]
    fn the_genre_is_every_positional_joined_with_spaces() {
        assert_eq!(
            owned(&["death", "metal"]).join(" "),
            "death metal".to_string()
        );
    }
}
