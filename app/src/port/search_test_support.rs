//! Test-only helpers shared by the search unit tests: a `fixture`-transport
//! fetcher, sample response bodies, and an options map.

#![cfg(test)]

use std::collections::HashMap;

use super::config::default_config;
use super::fetch::Fetcher;
use super::node::JsonNode;

/// Invented search responses, keeping the layout quirks of real ones: loose
/// whitespace, aliases after the link, and scores and dates in comments.
pub fn one_band_body() -> Vec<u8> {
    br#"{
	"error": "",
	"iTotalRecords": 1,
	"iTotalDisplayRecords": 1,
	"sEcho": 0,
	"aaData": [
				[
			"<a href=\"https://www.metal-archives.com/bands/Graveholm/1001\">Graveholm</a> (<strong>a.k.a.</strong> Grave Holm, Gravholm) <!-- 12.5 -->" ,	
			"Thrash/Death Metal" ,
			"Georgia"     		]
				]
}"#
    .to_vec()
}

/// Thirteen bands that share one name; their ids run from 2001 to 2013.
pub fn same_name_bands_body() -> Vec<u8> {
    let rows: Vec<String> = (2001..=2013)
        .map(|id| {
            format!(
                r#"[ "<a href=\"https://www.metal-archives.com/bands/Nightwend/{id}\">Nightwend</a>  <!-- 10.5 -->" ,	"Black Metal" , "Norway"     		]"#
            )
        })
        .collect();
    format!(
        r#"{{ "error": "", "iTotalRecords": 13, "iTotalDisplayRecords": 13, "sEcho": 0, "aaData": [ {} ] }}"#,
        rows.join(" , ")
    )
    .into_bytes()
}

/// The one album that tells band 2004 apart from its namesakes.
pub fn evidence_album_body() -> Vec<u8> {
    br#"{ "error": "", "iTotalRecords": 1, "iTotalDisplayRecords": 1, "sEcho": 0, "aaData": [
					[
			"<a href=\"https://www.metal-archives.com/bands/Nightwend/2004\" title=\"Nightwend (NO)\">Nightwend</a>",
			"<a href=\"https://www.metal-archives.com/albums/Nightwend/Ashes_Below/5001\">Ashes Below</a> <!-- 1.9 -->" ,
			"Full-length"      ,	
			"November 22nd, 2019 <!-- 2019-11-22 -->"     		]
				] }"#
    .to_vec()
}

/// A search without matches.
pub fn no_results_body() -> Vec<u8> {
    br#"{ "error": "", "iTotalRecords": 0, "iTotalDisplayRecords": 0, "sEcho": 0, "aaData": [
		] }"#
        .to_vec()
}

/// A single and an album by one band under the same title.
pub fn same_title_albums_body() -> Vec<u8> {
    br#"{ "error": "", "iTotalRecords": 2, "iTotalDisplayRecords": 2, "sEcho": 0, "aaData": [
					[
			"<a href=\"https://www.metal-archives.com/bands/Ironmarsh/6001\" title=\"Ironmarsh (US)\">Ironmarsh</a>",
			"<a href=\"https://www.metal-archives.com/albums/Ironmarsh/Hollow_Throne/6002\">Hollow Throne</a> <!-- 1.2 -->" ,
			"Single"      ,	
			"October 8th, 2020 <!-- 2020-10-08 -->"     		]
				,
					[
			"<a href=\"https://www.metal-archives.com/bands/Ironmarsh/6001\" title=\"Ironmarsh (US)\">Ironmarsh</a>",
			"<a href=\"https://www.metal-archives.com/albums/Ironmarsh/Hollow_Throne/6003\">Hollow Throne</a> <!-- 1.2 -->" ,
			"Full-length"      ,	
			"November 13th, 2020 <!-- 2020-11-13 -->"     		]
				] }"#
    .to_vec()
}

/// An advanced album search with type and format filters.
pub fn advanced_albums_body() -> Vec<u8> {
    br#"{ "error": "", "iTotalRecords": 276, "iTotalDisplayRecords": 276, "sEcho": 1, "aaData": [
					[
			"<a href=\"https://www.metal-archives.com/bands/Coldspire/3001\" title=\"Coldspire (US)\">Coldspire</a>",
			"<a href=\"https://www.metal-archives.com/albums/Coldspire/Second_Winter/3002\">Second Winter</a> <!-- 10.5 -->" ,
			"Full-length"      ,	
			"1990 <!-- 1990-00-00 -->"  ,	
			"TEST 001" ,	
			"12\" vinyl"  		]
				] }"#
    .to_vec()
}

/// An advanced song search with a lyrics link.
pub fn advanced_songs_body() -> Vec<u8> {
    br#"{ "error": "", "iTotalRecords": 53929, "iTotalDisplayRecords": 53929, "sEcho": 1, "aaData": [
					[
			"<a href=\"https://www.metal-archives.com/bands/Thornvale/4001\" title=\"Thornvale (US)\">Thornvale</a>",
			"<a href=\"https://www.metal-archives.com/albums/Thornvale/I%3A_Root_-_II%3A_Branch/4002\">I: Root / II: Branch</a>", 			"Full-length",
			"Seedfall"   ,
			"<a href=\"javascript:;\" id=\"lyricsLink_4003\" title=\"Toggle lyrics display\" class=\"viewLyrics iconContainer ui-state-default\"><span class=\"ui-icon ui-icon-script\">Edit song lyrics</span></a>" 		]
				] }"#
    .to_vec()
}

/// A `Fetcher` whose transport answers from the given bodies, never the
/// network and never the disk.
pub fn fixture_fetcher(bodies: &[(&[u8], &[u8])]) -> Fetcher {
    let mut config = default_config();
    config.transport = "fixture".to_string();
    config.cache_dir = std::env::temp_dir()
        .join("metallum-test-search-cache")
        .to_string_lossy()
        .into_owned();
    config.shared_state_dir = std::env::temp_dir()
        .join("metallum-test-search-shared")
        .to_string_lossy()
        .into_owned();
    config.policy.require_robots = false;
    let mut fetcher = Fetcher::new(config);
    for (url, body) in bodies {
        fetcher.fixture_bodies.insert(url.to_vec(), body.to_vec());
    }
    fetcher
}

/// A `Fetcher` whose policy denies every URL (`domain_not_allowed`).
pub fn denied_fetcher() -> Fetcher {
    let mut config = default_config();
    config.transport = "fixture".to_string();
    config.policy.require_robots = false;
    config.allowed_domains = vec!["example.com".to_string()];
    Fetcher::new(config)
}

/// The `--option value` map the CLI hands the command.
pub fn options(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// The object keys, in order.
pub fn keys(node: &JsonNode) -> Vec<String> {
    match node.as_object() {
        Some(fields) => fields
            .keys()
            .map(|key| String::from_utf8_lossy(key).into_owned())
            .collect(),
        None => Vec::new(),
    }
}
