//! AJAX endpoint construction: the
//! `queryParam`/`queryFlag`/`queryArray` helpers and the three endpoints.
//! Split out of `advanced_search.rs` to keep every file under 500 lines.

use super::advanced_search::{AdvancedAlbumQuery, AdvancedBandQuery, AdvancedSongQuery};
use super::search::encode_url;

/// `countryValue`: only the first selected country is sent.
pub fn country_value(values: &[Vec<u8>]) -> &[u8] {
    match values.first() {
        Some(value) => value,
        None => b"",
    }
}

fn separator(result: &mut Vec<u8>) {
    if !result.is_empty() && !result.ends_with(b"?") && !result.ends_with(b"&") {
        result.push(b'&');
    }
}

/// `queryParam`: empty values are dropped entirely.
fn query_param(result: &mut Vec<u8>, name: &str, value: &[u8]) {
    if value.is_empty() {
        return;
    }
    separator(result);
    result.extend_from_slice(name.as_bytes());
    result.push(b'=');
    result.extend_from_slice(&encode_url(value));
}

/// `queryFlag`: always sent, as `1` or `0`.
fn query_flag(result: &mut Vec<u8>, name: &str, value: bool) {
    separator(result);
    result.extend_from_slice(name.as_bytes());
    result.push(b'=');
    result.push(if value { b'1' } else { b'0' });
}

/// `queryArray`.
fn query_array(result: &mut Vec<u8>, name: &str, values: &[Vec<u8>]) {
    for value in values {
        separator(result);
        result.extend_from_slice(name.as_bytes());
        result.push(b'=');
        result.extend_from_slice(&encode_url(value));
    }
}

/// `queryArrayInts`.
fn query_array_ints(result: &mut Vec<u8>, name: &str, values: &[i64]) {
    for value in values {
        separator(result);
        result.extend_from_slice(name.as_bytes());
        result.push(b'=');
        result.extend_from_slice(value.to_string().as_bytes());
    }
}

fn pagination(result: &mut Vec<u8>, page: i64, limit: i64) {
    result.extend_from_slice(
        format!(
            "&sEcho=1&iDisplayStart={}&iDisplayLength={}",
            page * limit,
            limit
        )
        .as_bytes(),
    );
}

/// `advancedBandEndpoint`.
pub fn advanced_band_endpoint(query: &AdvancedBandQuery, page: i64, limit: i64) -> Vec<u8> {
    let mut result =
        b"https://www.metal-archives.com/search/ajax-advanced/searching/bands/?".to_vec();
    query_param(&mut result, "bandName", &query.band_name);
    if !query.band_name.is_empty() {
        query_flag(&mut result, "exactBandMatch", query.exact_band_match);
    }
    query_param(&mut result, "genre", &query.genre);
    query_param(&mut result, "country", country_value(&query.countries));
    if let Some(status) = query.statuses.first() {
        query_param(&mut result, "bandStatus", status.wire().as_bytes());
    }
    query_param(&mut result, "yearCreationFrom", &query.year_creation_from);
    query_param(&mut result, "yearCreationTo", &query.year_creation_to);
    query_param(&mut result, "bandNotes", &query.band_notes);
    query_param(&mut result, "themes", &query.themes);
    query_param(&mut result, "location", &query.location);
    query_param(&mut result, "bandLabelName", &query.band_label_name);
    query_flag(&mut result, "indieLabel", query.indie_label);
    pagination(&mut result, page, limit);
    result
}

/// `advancedAlbumEndpoint`.
pub fn advanced_album_endpoint(query: &AdvancedAlbumQuery, page: i64, limit: i64) -> Vec<u8> {
    let mut result =
        b"https://www.metal-archives.com/search/ajax-advanced/searching/albums/?".to_vec();
    query_param(&mut result, "bandName", &query.band_name);
    if !query.band_name.is_empty() {
        query_flag(&mut result, "exactBandMatch", query.exact_band_match);
    }
    query_param(&mut result, "releaseTitle", &query.release_title);
    if !query.release_title.is_empty() {
        query_flag(&mut result, "exactReleaseMatch", query.exact_release_match);
    }
    query_param(&mut result, "releaseYearFrom", &query.release_year_from);
    query_param(&mut result, "releaseMonthFrom", &query.release_month_from);
    query_param(&mut result, "releaseYearTo", &query.release_year_to);
    query_param(&mut result, "releaseMonthTo", &query.release_month_to);
    query_param(&mut result, "countries", country_value(&query.countries));
    query_param(&mut result, "location", &query.location);
    query_param(&mut result, "releaseLabelName", &query.release_label_name);
    query_flag(&mut result, "indieLabel", query.indie_label);
    query_param(
        &mut result,
        "releaseCatalogNumber",
        &query.release_catalog_number,
    );
    query_param(
        &mut result,
        "releaseIdentifiers",
        &query.release_identifiers,
    );
    query_param(
        &mut result,
        "releaseRecordingInfo",
        &query.release_recording_info,
    );
    query_param(
        &mut result,
        "releaseDescription",
        &query.release_description,
    );
    query_param(&mut result, "releaseNotes", &query.release_notes);
    query_param(&mut result, "genre", &query.genre);
    let types: Vec<i64> = query
        .release_types
        .iter()
        .map(|value| *value as i64)
        .collect();
    query_array_ints(&mut result, "releaseType[]", &types);
    let formats: Vec<Vec<u8>> = query
        .release_formats
        .iter()
        .map(|value| value.wire().as_bytes().to_vec())
        .collect();
    query_array(&mut result, "releaseFormat[]", &formats);
    pagination(&mut result, page, limit);
    result
}

/// `advancedSongEndpoint`.
pub fn advanced_song_endpoint(query: &AdvancedSongQuery, page: i64, limit: i64) -> Vec<u8> {
    let mut result =
        b"https://www.metal-archives.com/search/ajax-advanced/searching/songs/?".to_vec();
    query_param(&mut result, "songTitle", &query.song_title);
    if !query.song_title.is_empty() {
        query_flag(&mut result, "exactSongMatch", query.exact_song_match);
    }
    query_param(&mut result, "bandName", &query.band_name);
    if !query.band_name.is_empty() {
        query_flag(&mut result, "exactBandMatch", query.exact_band_match);
    }
    query_param(&mut result, "releaseTitle", &query.release_title);
    if !query.release_title.is_empty() {
        query_flag(&mut result, "exactReleaseMatch", query.exact_release_match);
    }
    query_param(&mut result, "lyrics", &query.lyrics);
    query_param(&mut result, "genre", &query.genre);
    let types: Vec<i64> = query
        .release_types
        .iter()
        .map(|value| *value as i64)
        .collect();
    query_array_ints(&mut result, "releaseType[]", &types);
    pagination(&mut result, page, limit);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::advanced_search::{BandStatus, ReleaseFormat, ReleaseType};

    fn band_query() -> AdvancedBandQuery {
        AdvancedBandQuery {
            genre: b"Death Metal".to_vec(),
            countries: vec![b"SE".to_vec()],
            statuses: vec![BandStatus::Active],
            ..AdvancedBandQuery::default()
        }
    }

    #[test]
    fn band_endpoint_is_exact() {
        assert_eq!(
            advanced_band_endpoint(&band_query(), 0, 200),
            b"https://www.metal-archives.com/search/ajax-advanced/searching/bands/?genre=Death+Metal&country=SE&bandStatus=1&indieLabel=0&sEcho=1&iDisplayStart=0&iDisplayLength=200"
        );
    }

    #[test]
    fn band_endpoint_sends_the_optional_filters_in_order() {
        let query = AdvancedBandQuery {
            band_name: b"Death".to_vec(),
            exact_band_match: true,
            year_creation_from: b"2018".to_vec(),
            year_creation_to: b"2024".to_vec(),
            band_notes: b"notes".to_vec(),
            themes: b"death".to_vec(),
            location: b"Tampa".to_vec(),
            band_label_name: b"Roadrunner".to_vec(),
            indie_label: true,
            statuses: vec![BandStatus::OnHold, BandStatus::SplitUp],
            ..AdvancedBandQuery::default()
        };
        assert_eq!(
            advanced_band_endpoint(&query, 0, 200),
            b"https://www.metal-archives.com/search/ajax-advanced/searching/bands/?bandName=Death&exactBandMatch=1&bandStatus=2&yearCreationFrom=2018&yearCreationTo=2024&bandNotes=notes&themes=death&location=Tampa&bandLabelName=Roadrunner&indieLabel=1&sEcho=1&iDisplayStart=0&iDisplayLength=200"
        );
    }

    #[test]
    fn album_endpoint_is_exact() {
        let query = AdvancedAlbumQuery {
            band_name: b"Death".to_vec(),
            release_year_from: b"1990".to_vec(),
            release_year_to: b"2000".to_vec(),
            release_types: vec![ReleaseType::FullLength, ReleaseType::Ep],
            release_formats: vec![ReleaseFormat::Cd, ReleaseFormat::Vinyl],
            ..AdvancedAlbumQuery::default()
        };
        assert_eq!(
            advanced_album_endpoint(&query, 0, 200),
            b"https://www.metal-archives.com/search/ajax-advanced/searching/albums/?bandName=Death&exactBandMatch=0&releaseYearFrom=1990&releaseYearTo=2000&indieLabel=0&releaseType[]=1&releaseType[]=5&releaseFormat[]=CD&releaseFormat[]=Vinyl%2A&sEcho=1&iDisplayStart=0&iDisplayLength=200"
        );
    }

    #[test]
    fn song_endpoint_is_exact() {
        let title = AdvancedSongQuery {
            song_title: b"Hammer Smashed Face".to_vec(),
            ..AdvancedSongQuery::default()
        };
        assert_eq!(
            advanced_song_endpoint(&title, 0, 200),
            b"https://www.metal-archives.com/search/ajax-advanced/searching/songs/?songTitle=Hammer+Smashed+Face&exactSongMatch=0&sEcho=1&iDisplayStart=0&iDisplayLength=200"
        );
        // `--lyrics` is in longNoVal, so it arrives as the flag value "true".
        let lyrics = AdvancedSongQuery {
            lyrics: b"true".to_vec(),
            ..AdvancedSongQuery::default()
        };
        assert_eq!(
            advanced_song_endpoint(&lyrics, 0, 200),
            b"https://www.metal-archives.com/search/ajax-advanced/searching/songs/?lyrics=true&sEcho=1&iDisplayStart=0&iDisplayLength=200"
        );
    }

    #[test]
    fn pagination_multiplies_page_by_limit() {
        let query = band_query();
        let url = advanced_band_endpoint(&query, 2, 20);
        let text = String::from_utf8(url).expect("an ASCII URL");
        assert!(text.ends_with("&sEcho=1&iDisplayStart=40&iDisplayLength=20"));
        let first =
            String::from_utf8(advanced_band_endpoint(&query, 0, 200)).expect("an ASCII URL");
        assert!(first.ends_with("&iDisplayStart=0&iDisplayLength=200"));
    }

    #[test]
    fn only_the_first_country_and_status_are_sent() {
        let query = AdvancedBandQuery {
            countries: vec![b"US".to_vec(), b"SE".to_vec()],
            statuses: vec![BandStatus::Disputed, BandStatus::Active],
            ..AdvancedBandQuery::default()
        };
        let text = String::from_utf8(advanced_band_endpoint(&query, 0, 200)).expect("an ASCII URL");
        assert!(text.contains("country=US&bandStatus=6&"));
        assert!(!text.contains("SE"));
    }
}
