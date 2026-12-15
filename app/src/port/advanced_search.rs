//! Query models, their AJAX
//! endpoints and the value parsers the CLI feeds them with.

/// `BandStatus`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BandStatus {
    Active = 1,
    OnHold,
    SplitUp,
    Unknown,
    ChangedName,
    Disputed,
}

impl BandStatus {
    /// `$ord(value)`, the wire value of the status filter.
    pub fn wire(self) -> String {
        (self as i64).to_string()
    }

    /// `$value`, which is how `%*` renders the enum in the query summary.
    pub fn name(self) -> &'static str {
        match self {
            BandStatus::Active => "bsActive",
            BandStatus::OnHold => "bsOnHold",
            BandStatus::SplitUp => "bsSplitUp",
            BandStatus::Unknown => "bsUnknown",
            BandStatus::ChangedName => "bsChangedName",
            BandStatus::Disputed => "bsDisputed",
        }
    }
}

/// `ReleaseType`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReleaseType {
    FullLength = 1,
    LiveAlbum,
    Demo,
    Single,
    Ep,
    Video,
    BoxedSet,
    Split,
    Compilation,
    SplitVideo,
    Collaboration,
}

impl ReleaseType {
    /// `$ord(value)`. `releaseTypeWire` has no caller: the album
    /// and song endpoints send `ord(value)` through `queryArrayInts`.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "releaseTypeWire has no caller yet")
    )]
    pub fn wire(self) -> String {
        (self as i64).to_string()
    }

    /// `$value`.
    pub fn name(self) -> &'static str {
        match self {
            ReleaseType::FullLength => "rtFullLength",
            ReleaseType::LiveAlbum => "rtLiveAlbum",
            ReleaseType::Demo => "rtDemo",
            ReleaseType::Single => "rtSingle",
            ReleaseType::Ep => "rtEP",
            ReleaseType::Video => "rtVideo",
            ReleaseType::BoxedSet => "rtBoxedSet",
            ReleaseType::Split => "rtSplit",
            ReleaseType::Compilation => "rtCompilation",
            ReleaseType::SplitVideo => "rtSplitVideo",
            ReleaseType::Collaboration => "rtCollaboration",
        }
    }
}

/// `ReleaseFormat`, whose string values are written out explicitly.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReleaseFormat {
    Cd,
    Cassette,
    Vinyl,
    Vhs,
    Dvd,
    Digital,
    BluRay,
    Other,
}

impl ReleaseFormat {
    /// `$value`.
    pub fn wire(self) -> &'static str {
        match self {
            ReleaseFormat::Cd => "CD",
            ReleaseFormat::Cassette => "Cassette*",
            ReleaseFormat::Vinyl => "Vinyl*",
            ReleaseFormat::Vhs => "VHS",
            ReleaseFormat::Dvd => "DVD",
            ReleaseFormat::Digital => "Digital",
            ReleaseFormat::BluRay => "Blu-ray*",
            ReleaseFormat::Other => "Other",
        }
    }
}

/// `AdvancedRowContext`: which filters change a row's columns.
#[derive(Clone, Copy, Debug, Default)]
pub struct AdvancedRowContext {
    pub has_type_filter: bool,
    pub has_format_filter: bool,
    pub has_year_filter: bool,
    pub has_genre_filter: bool,
    /// `hasBandFilter` is never set or read; kept for the query model.
    #[expect(dead_code, reason = "nothing reads hasBandFilter yet")]
    pub has_band_filter: bool,
}

/// `AdvancedBandQuery`.
#[derive(Clone, Debug, Default)]
pub struct AdvancedBandQuery {
    pub band_name: Vec<u8>,
    pub exact_band_match: bool,
    pub genre: Vec<u8>,
    pub countries: Vec<Vec<u8>>,
    pub year_creation_from: Vec<u8>,
    pub year_creation_to: Vec<u8>,
    pub band_notes: Vec<u8>,
    pub statuses: Vec<BandStatus>,
    pub themes: Vec<u8>,
    pub location: Vec<u8>,
    pub band_label_name: Vec<u8>,
    pub indie_label: bool,
}

/// `AdvancedAlbumQuery`.
#[derive(Clone, Debug, Default)]
pub struct AdvancedAlbumQuery {
    pub band_name: Vec<u8>,
    pub exact_band_match: bool,
    pub release_title: Vec<u8>,
    pub exact_release_match: bool,
    pub release_year_from: Vec<u8>,
    pub release_month_from: Vec<u8>,
    pub release_year_to: Vec<u8>,
    pub release_month_to: Vec<u8>,
    pub countries: Vec<Vec<u8>>,
    pub location: Vec<u8>,
    pub release_label_name: Vec<u8>,
    pub indie_label: bool,
    pub release_catalog_number: Vec<u8>,
    pub release_identifiers: Vec<u8>,
    pub release_recording_info: Vec<u8>,
    pub release_description: Vec<u8>,
    pub release_notes: Vec<u8>,
    pub genre: Vec<u8>,
    pub release_types: Vec<ReleaseType>,
    pub release_formats: Vec<ReleaseFormat>,
}

/// `AdvancedSongQuery`.
#[derive(Clone, Debug, Default)]
pub struct AdvancedSongQuery {
    pub song_title: Vec<u8>,
    pub exact_song_match: bool,
    pub band_name: Vec<u8>,
    pub exact_band_match: bool,
    pub release_title: Vec<u8>,
    pub exact_release_match: bool,
    pub lyrics: Vec<u8>,
    pub genre: Vec<u8>,
    pub release_types: Vec<ReleaseType>,
}

/// `AdvancedColumns`: the display columns per kind. A `KeyError` is raised for
/// any other kind, which the CLI cannot reach (it maps every kind to one of
/// the three queries), so the port returns an empty list there.
pub fn advanced_columns(kind: &[u8]) -> Vec<&'static str> {
    match kind {
        b"band" => vec!["band", "genre", "location", "year"],
        b"album" => vec!["band", "album", "type", "year", "catalog", "format"],
        b"song" => vec!["band", "release", "type", "song", "lyrics"],
        _ => Vec::new(),
    }
}

/// `parseEnum[BandStatus]("bs" & value[0].toUpperAscii() & value[1..^1])`:
/// `parseEnum` compares style-insensitively, so only case and underscores are
/// ignored. `getListOpt` drops empty values before this runs.
fn enum_fallback(value: &str, prefix: &str) -> String {
    let folded: String = value
        .chars()
        .filter(|&character| character != '_')
        .collect::<String>()
        .to_ascii_lowercase();
    format!("{prefix}{folded}")
}

/// `parseStatuses`.
pub fn parse_statuses(values: &[String]) -> Vec<BandStatus> {
    let mut result = Vec::new();
    for value in values {
        match value.to_ascii_lowercase().as_str() {
            "active" => result.push(BandStatus::Active),
            "on-hold" | "onhold" => result.push(BandStatus::OnHold),
            "split-up" | "splitup" => result.push(BandStatus::SplitUp),
            "unknown" => result.push(BandStatus::Unknown),
            "changed-name" | "changedname" => result.push(BandStatus::ChangedName),
            "disputed" => result.push(BandStatus::Disputed),
            lowered => {
                let wanted = enum_fallback(lowered, "bs");
                for status in [
                    BandStatus::Active,
                    BandStatus::OnHold,
                    BandStatus::SplitUp,
                    BandStatus::Unknown,
                    BandStatus::ChangedName,
                    BandStatus::Disputed,
                ] {
                    if status.name().to_ascii_lowercase() == wanted {
                        result.push(status);
                        break;
                    }
                }
            }
        }
    }
    result
}

/// `parseReleaseTypes`.
pub fn parse_release_types(values: &[String]) -> Vec<ReleaseType> {
    let mut result = Vec::new();
    for value in values {
        match value.to_ascii_lowercase().as_str() {
            "full-length" | "full length" => result.push(ReleaseType::FullLength),
            "live-album" | "live album" => result.push(ReleaseType::LiveAlbum),
            "demo" => result.push(ReleaseType::Demo),
            "single" => result.push(ReleaseType::Single),
            "ep" => result.push(ReleaseType::Ep),
            "video" => result.push(ReleaseType::Video),
            "boxed-set" | "boxed set" => result.push(ReleaseType::BoxedSet),
            "split" => result.push(ReleaseType::Split),
            "compilation" => result.push(ReleaseType::Compilation),
            "split-video" | "split video" => result.push(ReleaseType::SplitVideo),
            "collaboration" => result.push(ReleaseType::Collaboration),
            lowered => {
                let wanted = enum_fallback(lowered, "rt");
                for release_type in [
                    ReleaseType::FullLength,
                    ReleaseType::LiveAlbum,
                    ReleaseType::Demo,
                    ReleaseType::Single,
                    ReleaseType::Ep,
                    ReleaseType::Video,
                    ReleaseType::BoxedSet,
                    ReleaseType::Split,
                    ReleaseType::Compilation,
                    ReleaseType::SplitVideo,
                    ReleaseType::Collaboration,
                ] {
                    if release_type.name().to_ascii_lowercase() == wanted {
                        result.push(release_type);
                        break;
                    }
                }
            }
        }
    }
    result
}

/// `parseReleaseFormats`: an unknown value is silently dropped.
pub fn parse_release_formats(values: &[String]) -> Vec<ReleaseFormat> {
    let mut result = Vec::new();
    for value in values {
        match value.to_ascii_lowercase().as_str() {
            "cd" => result.push(ReleaseFormat::Cd),
            "cassette" | "cassette*" => result.push(ReleaseFormat::Cassette),
            "vinyl" | "vinyl*" => result.push(ReleaseFormat::Vinyl),
            "vhs" => result.push(ReleaseFormat::Vhs),
            "dvd" => result.push(ReleaseFormat::Dvd),
            "digital" => result.push(ReleaseFormat::Digital),
            "blu-ray" | "bluray" | "blu-ray*" => result.push(ReleaseFormat::BluRay),
            "other" => result.push(ReleaseFormat::Other),
            _ => {}
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn status_wire_values_and_names() {
        assert_eq!(BandStatus::Active.wire(), "1");
        assert_eq!(BandStatus::Disputed.wire(), "6");
        assert_eq!(BandStatus::Active.name(), "bsActive");
        assert_eq!(BandStatus::ChangedName.name(), "bsChangedName");
        assert_eq!(ReleaseType::FullLength.wire(), "1");
        assert_eq!(ReleaseType::Ep.wire(), "5");
        assert_eq!(ReleaseType::Collaboration.wire(), "11");
        assert_eq!(ReleaseType::FullLength.name(), "rtFullLength");
        assert_eq!(ReleaseFormat::Cd.wire(), "CD");
        assert_eq!(ReleaseFormat::Vinyl.wire(), "Vinyl*");
        assert_eq!(ReleaseFormat::BluRay.wire(), "Blu-ray*");
    }

    #[test]
    fn parse_statuses_matches_the_table_and_fallback() {
        assert_eq!(parse_statuses(&owned(&["active"])), [BandStatus::Active]);
        assert_eq!(
            parse_statuses(&owned(&["on-hold", "onhold"])),
            [BandStatus::OnHold, BandStatus::OnHold]
        );
        assert_eq!(
            parse_statuses(&owned(&["split-up", "SPLITUP", "changed-name", "disputed"])),
            [
                BandStatus::SplitUp,
                BandStatus::SplitUp,
                BandStatus::ChangedName,
                BandStatus::Disputed
            ]
        );
        // The parseEnum fallback compares style-insensitively.
        assert_eq!(
            parse_statuses(&owned(&["changed_name", "On_Hold"])),
            [BandStatus::ChangedName, BandStatus::OnHold]
        );
        assert_eq!(parse_statuses(&owned(&["nonsense", "bsActive"])), []);
        assert_eq!(parse_statuses(&[]), []);
    }

    #[test]
    fn parse_release_types_matches_the_table_and_fallback() {
        assert_eq!(
            parse_release_types(&owned(&["full-length", "ep"])),
            [ReleaseType::FullLength, ReleaseType::Ep]
        );
        // The CLI splits on commas first, so a joined value never matches.
        assert_eq!(parse_release_types(&owned(&["full-length,ep"])), []);
        assert_eq!(
            parse_release_types(&owned(&["full-length", "full length"])),
            [ReleaseType::FullLength, ReleaseType::FullLength]
        );
        assert_eq!(
            parse_release_types(&owned(&[
                "live-album",
                "demo",
                "single",
                "ep",
                "video",
                "boxed-set",
                "split",
                "compilation",
                "split-video",
                "collaboration"
            ])),
            [
                ReleaseType::LiveAlbum,
                ReleaseType::Demo,
                ReleaseType::Single,
                ReleaseType::Ep,
                ReleaseType::Video,
                ReleaseType::BoxedSet,
                ReleaseType::Split,
                ReleaseType::Compilation,
                ReleaseType::SplitVideo,
                ReleaseType::Collaboration
            ]
        );
        // Underscores are ignored by parseEnum.
        assert_eq!(
            parse_release_types(&owned(&["full_length", "boxed_set"])),
            [ReleaseType::FullLength, ReleaseType::BoxedSet]
        );
        assert_eq!(parse_release_types(&owned(&["nonsense"])), []);
    }

    #[test]
    fn parse_release_formats_maps_the_wire_names() {
        assert_eq!(
            parse_release_formats(&owned(&["cd", "Cassette", "vinyl", "Vinyl*"])),
            [
                ReleaseFormat::Cd,
                ReleaseFormat::Cassette,
                ReleaseFormat::Vinyl,
                ReleaseFormat::Vinyl
            ]
        );
        assert_eq!(
            parse_release_formats(&owned(&["vhs", "dvd", "digital", "blu-ray", "other"])),
            [
                ReleaseFormat::Vhs,
                ReleaseFormat::Dvd,
                ReleaseFormat::Digital,
                ReleaseFormat::BluRay,
                ReleaseFormat::Other
            ]
        );
        assert_eq!(
            parse_release_formats(&owned(&["bluray"])),
            [ReleaseFormat::BluRay]
        );
        assert_eq!(parse_release_formats(&owned(&["8-track"])), []);
    }

    #[test]
    fn advanced_columns_match_the_table() {
        assert_eq!(
            advanced_columns(b"band"),
            ["band", "genre", "location", "year"]
        );
        assert_eq!(
            advanced_columns(b"album"),
            ["band", "album", "type", "year", "catalog", "format"]
        );
        assert_eq!(
            advanced_columns(b"song"),
            ["band", "release", "type", "song", "lyrics"]
        );
        assert!(advanced_columns(b"artist").is_empty());
    }

    #[test]
    fn country_value_only_sends_the_first_country() {
        use crate::port::advanced_search_endpoint::country_value;
        assert_eq!(country_value(&[]), b"");
        assert_eq!(country_value(&[b"US".to_vec(), b"SE".to_vec()]), b"US");
    }
}
