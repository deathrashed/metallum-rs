//! `search` and `resolve` branches: the advanced-query builders,
//! integer parsing for `--page`/`--limit`, and the dispatch to the
//! search modules. Split out of `commands.rs` to stay under 500 lines.

use std::collections::HashMap;

use super::advanced_search::{
    AdvancedAlbumQuery, AdvancedBandQuery, AdvancedSongQuery, parse_release_formats,
    parse_release_types, parse_statuses,
};
use super::advanced_search_rows::{
    advanced_album_search_json, advanced_band_search_json, advanced_song_search_json,
};
use super::args::{get_list_opt, get_opt};
use super::commands::configured;
use super::fetch::Fetcher;
use super::output::{emit_result, emit_result_with_format};
use super::search_resolve::resolve_json;
use super::search_result::search_json;

/// `getListOpt` when only the first value is used. `getListOpt` drops empty
/// items, so the list never holds an empty string.
fn first_list(options: &HashMap<String, String>, name: &str) -> Vec<Vec<u8>> {
    match get_list_opt(options, name).first() {
        Some(value) => vec![value.clone().into_bytes()],
        None => Vec::new(),
    }
}

/// `advancedBandQueryFrom`.
pub fn advanced_band_query_from(options: &HashMap<String, String>) -> AdvancedBandQuery {
    let statuses = parse_statuses(&get_list_opt(options, "status"));
    AdvancedBandQuery {
        band_name: get_opt(options, "band", &get_opt(options, "name", "")).into_bytes(),
        exact_band_match: options.contains_key("exact-band"),
        genre: get_opt(options, "genre", "").into_bytes(),
        countries: first_list(options, "country"),
        year_creation_from: get_opt(options, "formed-from", "").into_bytes(),
        year_creation_to: get_opt(options, "formed-to", "").into_bytes(),
        band_notes: get_opt(options, "notes", "").into_bytes(),
        statuses: statuses.first().copied().into_iter().collect(),
        themes: get_opt(options, "themes", "").into_bytes(),
        location: get_opt(options, "location", "").into_bytes(),
        band_label_name: get_opt(options, "label", "").into_bytes(),
        indie_label: options.contains_key("indie-label"),
    }
}

/// `advancedAlbumQueryFrom`.
pub fn advanced_album_query_from(options: &HashMap<String, String>) -> AdvancedAlbumQuery {
    AdvancedAlbumQuery {
        band_name: get_opt(options, "band", "").into_bytes(),
        exact_band_match: options.contains_key("exact-band"),
        release_title: get_opt(options, "title", &get_opt(options, "name", "")).into_bytes(),
        exact_release_match: options.contains_key("exact-release"),
        release_year_from: get_opt(options, "year-from", "").into_bytes(),
        release_month_from: get_opt(options, "month-from", "").into_bytes(),
        release_year_to: get_opt(options, "year-to", "").into_bytes(),
        release_month_to: get_opt(options, "month-to", "").into_bytes(),
        countries: first_list(options, "country"),
        location: get_opt(options, "location", "").into_bytes(),
        release_label_name: get_opt(options, "label", "").into_bytes(),
        indie_label: options.contains_key("indie-label"),
        release_catalog_number: get_opt(options, "catalog", "").into_bytes(),
        release_identifiers: get_opt(options, "identifier", "").into_bytes(),
        release_recording_info: get_opt(options, "recording-info", "").into_bytes(),
        release_description: get_opt(options, "description", "").into_bytes(),
        release_notes: get_opt(options, "notes", "").into_bytes(),
        genre: get_opt(options, "genre", "").into_bytes(),
        release_types: parse_release_types(&get_list_opt(options, "type")),
        release_formats: parse_release_formats(&get_list_opt(options, "format")),
    }
}

/// `advancedSongQueryFrom`: `--lyrics` is in `longNoVal`, so it only ever
/// arrives as the flag value `"true"`.
pub fn advanced_song_query_from(options: &HashMap<String, String>) -> AdvancedSongQuery {
    AdvancedSongQuery {
        song_title: get_opt(options, "title", &get_opt(options, "name", "")).into_bytes(),
        exact_song_match: options.contains_key("exact-title"),
        band_name: get_opt(options, "band", "").into_bytes(),
        exact_band_match: options.contains_key("exact-band"),
        release_title: get_opt(options, "release", "").into_bytes(),
        exact_release_match: options.contains_key("exact-release"),
        lyrics: get_opt(options, "lyrics", "").into_bytes(),
        genre: Vec::new(),
        release_types: Vec::new(),
    }
}

/// `parseutils.rawParseInt` plus `strutils.parseInt`: an optional sign, decimal
/// digits with `_` separators, and the whole string consumed.
fn raw_parse_int(text: &[u8]) -> Result<(i64, usize), String> {
    // The accepted syntax accumulates negatively and multiplies by `sign` at the end, where
    // `-1` is the sign of a positive input.
    let mut sign: i64 = -1;
    let mut index = 0;
    if index < text.len() {
        if text[index] == b'+' {
            index += 1;
        } else if text[index] == b'-' {
            index += 1;
            sign = 1;
        }
    }
    if index >= text.len() || !text[index].is_ascii_digit() {
        return Ok((0, 0));
    }
    let mut value: i64 = 0;
    while index < text.len() && text[index].is_ascii_digit() {
        let digit = i64::from(text[index] - b'0');
        if value >= (i64::MIN + digit) / 10 {
            value = value * 10 - digit;
        } else {
            return Err("Parsed integer outside of valid range".to_string());
        }
        index += 1;
        while index < text.len() && text[index] == b'_' {
            index += 1;
        }
    }
    if sign == -1 && value == i64::MIN {
        return Err("Parsed integer outside of valid range".to_string());
    }
    Ok((value * sign, index))
}

/// Integer option parsing, messages included.
pub fn parse_int_option(text: &str) -> Result<i64, String> {
    let (value, consumed) = raw_parse_int(text.as_bytes())?;
    if consumed != text.len() || consumed == 0 {
        return Err(format!("invalid integer: {text}"));
    }
    Ok(value)
}

/// `search [--advanced] KIND [QUERY]`: the advanced branch builds its query
/// from options and always renders through `--output-format`.
pub fn run_search(
    positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    let mut fetcher = Fetcher::new(configured(options)?);
    let page = parse_int_option(&get_opt(options, "page", "0"))?;
    let limit = parse_int_option(&get_opt(options, "limit", "200"))?;
    let dry_run = options.contains_key("dry-run");
    let refresh = options.contains_key("refresh");
    let no_cache = options.contains_key("no-cache");
    if options.contains_key("advanced") {
        let Some(argument) = positionals.first() else {
            return Err("search --advanced requires KIND".to_string());
        };
        let kind = argument.to_ascii_lowercase();
        let value = match kind.as_str() {
            "band" | "artist" => advanced_band_search_json(
                &mut fetcher,
                &advanced_band_query_from(options),
                page,
                limit,
                dry_run,
                refresh,
                no_cache,
            ),
            "album" => advanced_album_search_json(
                &mut fetcher,
                &advanced_album_query_from(options),
                page,
                limit,
                dry_run,
                refresh,
                no_cache,
            ),
            "song" | "member" | "person" => advanced_song_search_json(
                &mut fetcher,
                &advanced_song_query_from(options),
                page,
                limit,
                dry_run,
                refresh,
                no_cache,
            ),
            _ => return Err(format!("unsupported advanced search kind: {kind}")),
        };
        return emit_result_with_format(
            &value,
            options,
            &get_opt(options, "output-format", "json"),
        );
    }
    if positionals.len() < 2 {
        return Err("search requires KIND QUERY".to_string());
    }
    let value = search_json(
        &mut fetcher,
        positionals[0].as_bytes(),
        positionals[1].as_bytes(),
        dry_run,
        refresh,
        no_cache,
    )?;
    emit_result(&value, options)
}

/// `resolve KIND QUERY [--artist --album --country --genre]`.
pub fn run_resolve(
    positionals: &[String],
    options: &HashMap<String, String>,
) -> Result<i32, String> {
    if positionals.len() < 2 {
        return Err("resolve requires KIND QUERY".to_string());
    }
    let mut fetcher = Fetcher::new(configured(options)?);
    let artist = get_opt(options, "artist", "");
    let album = get_opt(options, "album", "");
    let country = get_opt(options, "country", "");
    let genre = get_opt(options, "genre", "");
    let value = resolve_json(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::search_test_support::options;

    fn owned(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn parse_int_option_accepts_signs_and_underscores() {
        assert_eq!(parse_int_option("0"), Ok(0));
        assert_eq!(parse_int_option("200"), Ok(200));
        assert_eq!(parse_int_option("+5"), Ok(5));
        assert_eq!(parse_int_option("-5"), Ok(-5));
        assert_eq!(parse_int_option("1_000"), Ok(1000));
        assert_eq!(parse_int_option("007"), Ok(7));
        assert_eq!(parse_int_option("9223372036854775807"), Ok(i64::MAX));
        assert_eq!(parse_int_option("-9223372036854775807"), Ok(-i64::MAX));
        // `-9223372036854775808` is the one boundary value accepted.
        assert_eq!(parse_int_option("-9223372036854775808"), Ok(i64::MIN));
    }

    #[test]
    fn parse_int_option_rejects_malformed_text() {
        assert_eq!(
            parse_int_option("abc"),
            Err("invalid integer: abc".to_string())
        );
        assert_eq!(
            parse_int_option("12abc"),
            Err("invalid integer: 12abc".to_string())
        );
        assert_eq!(parse_int_option(""), Err("invalid integer: ".to_string()));
        assert_eq!(parse_int_option("+"), Err("invalid integer: +".to_string()));
        assert_eq!(
            parse_int_option("9223372036854775808"),
            Err("Parsed integer outside of valid range".to_string())
        );
        assert_eq!(
            parse_int_option("9223372036854775807_0"),
            Err("Parsed integer outside of valid range".to_string())
        );
    }

    #[test]
    fn the_band_query_reads_every_option() {
        let query = advanced_band_query_from(&options(&[
            ("name", "Death"),
            ("genre", "Death Metal"),
            ("country", "SE,US"),
            ("formed-from", "1983"),
            ("formed-to", "2001"),
            ("notes", "notes"),
            ("status", "active,split-up"),
            ("themes", "death"),
            ("location", "Tampa"),
            ("label", "Roadrunner"),
            ("exact-band", "true"),
            ("indie-label", "true"),
        ]));
        assert_eq!(query.band_name, b"Death");
        assert!(query.exact_band_match);
        assert_eq!(query.genre, b"Death Metal");
        assert_eq!(query.countries, [b"SE".to_vec()]);
        assert_eq!(query.year_creation_from, b"1983");
        assert_eq!(query.year_creation_to, b"2001");
        assert_eq!(query.band_notes, b"notes");
        assert_eq!(
            query.statuses,
            [crate::port::advanced_search::BandStatus::Active]
        );
        assert_eq!(query.themes, b"death");
        assert_eq!(query.location, b"Tampa");
        assert_eq!(query.band_label_name, b"Roadrunner");
        assert!(query.indie_label);
    }

    #[test]
    fn the_band_query_prefers_band_over_name_and_defaults_to_empty() {
        let query = advanced_band_query_from(&options(&[("band", "X"), ("name", "Y")]));
        assert_eq!(query.band_name, b"X");
        let empty = advanced_band_query_from(&options(&[]));
        assert_eq!(empty.band_name, b"");
        assert!(!empty.exact_band_match);
        assert!(empty.statuses.is_empty());
        assert!(empty.countries.is_empty());
    }

    #[test]
    fn the_album_query_splits_lists_and_reads_the_flags() {
        let query = advanced_album_query_from(&options(&[
            ("band", "Death"),
            ("title", "Symbolic"),
            ("year-from", "1990"),
            ("month-from", "3"),
            ("year-to", "2000"),
            ("month-to", "12"),
            ("country", "US"),
            ("location", "Tampa"),
            ("label", "Roadrunner"),
            ("catalog", "RR 8950"),
            ("identifier", "barcode"),
            ("recording-info", "studio"),
            ("description", "description"),
            ("notes", "notes"),
            ("genre", "Death Metal"),
            ("type", "full-length, ep"),
            ("format", "cd, vinyl"),
            ("exact-band", "true"),
            ("exact-release", "true"),
            ("indie-label", "true"),
        ]));
        assert_eq!(query.band_name, b"Death");
        assert_eq!(query.release_title, b"Symbolic");
        assert_eq!(query.release_year_from, b"1990");
        assert_eq!(query.release_month_from, b"3");
        assert_eq!(query.release_year_to, b"2000");
        assert_eq!(query.release_month_to, b"12");
        assert_eq!(query.countries, [b"US".to_vec()]);
        assert_eq!(query.release_catalog_number, b"RR 8950");
        assert_eq!(query.release_identifiers, b"barcode");
        assert_eq!(query.release_recording_info, b"studio");
        assert_eq!(query.release_description, b"description");
        assert_eq!(query.release_notes, b"notes");
        assert_eq!(query.genre, b"Death Metal");
        assert_eq!(query.release_types.len(), 2);
        assert_eq!(query.release_formats.len(), 2);
        assert!(query.exact_band_match);
        assert!(query.exact_release_match);
        assert!(query.indie_label);
    }

    #[test]
    fn the_song_query_reads_title_flags_and_types() {
        let query = advanced_song_query_from(&options(&[
            ("name", "Hammer Smashed Face"),
            ("band", "Cannibal Corpse"),
            ("release", "The Bleeding"),
            ("lyrics", "true"),
            ("genre", "Death Metal"),
            ("type", "full-length"),
            ("exact-title", "true"),
            ("exact-band", "true"),
            ("exact-release", "true"),
        ]));
        assert_eq!(query.song_title, b"Hammer Smashed Face");
        assert!(query.exact_song_match);
        assert_eq!(query.band_name, b"Cannibal Corpse");
        assert!(query.exact_band_match);
        assert_eq!(query.release_title, b"The Bleeding");
        assert!(query.exact_release_match);
        assert_eq!(query.lyrics, b"true");
        // `advancedSongQueryFrom` never copies --genre or --type: the song
        // endpoint only ever sees a title, a band, a release and the flag.
        assert_eq!(query.genre, b"");
        assert!(query.release_types.is_empty());
    }

    #[test]
    fn search_needs_a_kind_and_a_query() {
        assert_eq!(
            run_search(&owned(&["band"]), &options(&[])),
            Err("search requires KIND QUERY".to_string())
        );
        assert_eq!(
            run_search(&[], &options(&[])),
            Err("search requires KIND QUERY".to_string())
        );
        assert_eq!(
            run_search(&[], &options(&[("advanced", "true")])),
            Err("search --advanced requires KIND".to_string())
        );
        assert_eq!(
            run_search(&owned(&["planet"]), &options(&[("advanced", "true")])),
            Err("unsupported advanced search kind: planet".to_string())
        );
        assert_eq!(
            run_search(&owned(&["PLANET"]), &options(&[("advanced", "true")])),
            Err("unsupported advanced search kind: planet".to_string())
        );
    }

    #[test]
    fn page_and_limit_are_parsed_before_the_argument_check() {
        assert_eq!(
            run_search(&owned(&[]), &options(&[("page", "abc")])),
            Err("invalid integer: abc".to_string())
        );
        assert_eq!(
            run_search(&owned(&[]), &options(&[("limit", "many")])),
            Err("invalid integer: many".to_string())
        );
    }

    #[test]
    fn resolve_needs_a_kind_and_a_query() {
        assert_eq!(
            run_resolve(&owned(&["band"]), &options(&[])),
            Err("resolve requires KIND QUERY".to_string())
        );
        assert_eq!(
            run_resolve(&[], &options(&[])),
            Err("resolve requires KIND QUERY".to_string())
        );
    }
}
