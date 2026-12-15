//! The types `parsers` and
//! `validate` need: the field/link/entity records and their JSON shapes.
//!
//! `ParsedEntity.fields` is a `SlotTable<FieldValue>`, so `entityJson`
//! emits its keys in slot order; every other object is
//! `%*`, i.e. insertion order. Strings are encoded as UTF-8 on output.

use crate::port::node::JsonNode;
use crate::port::slot_table::SlotTable;
use crate::port::types::SCHEMA_VERSION;

#[expect(dead_code, reason = "only observed/unavailable are built today")]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provenance {
    Observed,
    Normalized,
    Inferred,
    Unavailable,
    NotApplicable,
}

impl Provenance {
    /// `$provenance` (the enum field name).
    pub fn as_str(self) -> &'static str {
        match self {
            Provenance::Observed => "observed",
            Provenance::Normalized => "normalized",
            Provenance::Inferred => "inferred",
            Provenance::Unavailable => "unavailable",
            Provenance::NotApplicable => "notApplicable",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Confidence {
    High,
    Medium,
    Low,
}

impl Confidence {
    pub fn as_str(self) -> &'static str {
        match self {
            Confidence::High => "high",
            Confidence::Medium => "medium",
            Confidence::Low => "low",
        }
    }
}

#[derive(Clone, Debug)]
pub struct FieldValue {
    pub value: JsonNode,
    pub raw_value: JsonNode,
    pub source_url: Vec<u8>,
    pub selector: Vec<u8>,
    pub provenance: Provenance,
    pub confidence: Confidence,
    pub notes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct LinkRecord {
    pub text: Vec<u8>,
    pub raw_url: Vec<u8>,
    pub url: Vec<u8>,
    pub title: Vec<u8>,
    pub rel: Vec<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct Relationship {
    pub source_type: Vec<u8>,
    pub target_type: Vec<u8>,
    pub url: Vec<u8>,
    pub label: Vec<u8>,
}

pub struct ParsedEntity {
    pub entity_type: Vec<u8>,
    pub schema_version: Vec<u8>,
    pub source_url: Vec<u8>,
    pub canonical_url: Vec<u8>,
    pub retrieved_at: Vec<u8>,
    pub content_hash: Vec<u8>,
    /// Iteration order is slot order.
    pub fields: SlotTable<FieldValue>,
    pub raw_fields: JsonNode,
    pub links: Vec<LinkRecord>,
    pub relationships: Vec<Relationship>,
    pub warnings: Vec<Vec<u8>>,
}

impl ParsedEntity {
    pub fn schema_version() -> Vec<u8> {
        SCHEMA_VERSION.as_bytes().to_vec()
    }

    /// `entity.fields.hasKey(key)`
    pub fn has_field(&self, key: &[u8]) -> bool {
        self.fields.get(key).is_some()
    }

    /// `entity.fields[key]` for reading.
    pub fn field(&self, key: &[u8]) -> Option<&FieldValue> {
        self.fields.get(key)
    }
}

/// `nowUtc`: `now().utc.format("yyyy-MM-dd'T'HH:mm:ss'Z'")`.
pub fn now_utc() -> Vec<u8> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        of_day / 3_600,
        (of_day % 3_600) / 60,
        of_day % 60
    )
    .into_bytes()
}

/// Days since 1970-01-01 → `(year, month, day)` in the proleptic Gregorian
/// calendar (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// `emptyField`.
pub fn empty_field(source_url: &[u8], selector: &[u8]) -> FieldValue {
    empty_field_with(source_url, selector, b"")
}

/// `emptyField(sourceUrl, selector, notes)`.
pub fn empty_field_with(source_url: &[u8], selector: &[u8], notes: &[u8]) -> FieldValue {
    FieldValue {
        value: JsonNode::Null,
        raw_value: JsonNode::Null,
        source_url: source_url.to_vec(),
        selector: selector.to_vec(),
        provenance: Provenance::Unavailable,
        confidence: Confidence::Low,
        notes: notes.to_vec(),
    }
}

/// `observedField`. No `rawValue` means "reuse `value`", which
/// callers spell out as `value.clone()`.
pub fn observed_field(
    value: JsonNode,
    raw_value: JsonNode,
    source_url: &[u8],
    selector: &[u8],
    confidence: Confidence,
    notes: &[u8],
) -> FieldValue {
    FieldValue {
        value,
        raw_value,
        source_url: source_url.to_vec(),
        selector: selector.to_vec(),
        provenance: Provenance::Observed,
        confidence,
        notes: notes.to_vec(),
    }
}

/// `normalizedField`.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "`normalizedField` has no caller yet")
)]
pub fn normalized_field(
    value: JsonNode,
    raw_value: JsonNode,
    source_url: &[u8],
    selector: &[u8],
    confidence: Confidence,
    notes: &[u8],
) -> FieldValue {
    FieldValue {
        value,
        raw_value,
        source_url: source_url.to_vec(),
        selector: selector.to_vec(),
        provenance: Provenance::Normalized,
        confidence,
        notes: notes.to_vec(),
    }
}

/// `jstr`
pub fn jstr(value: &[u8]) -> JsonNode {
    JsonNode::string(value)
}

/// `fieldJson`
pub fn field_json(field: &FieldValue) -> JsonNode {
    JsonNode::object(vec![
        ("value", field.value.clone()),
        ("raw_value", field.raw_value.clone()),
        ("source_url", jstr(&field.source_url)),
        ("selector", jstr(&field.selector)),
        ("provenance", JsonNode::string(field.provenance.as_str())),
        ("confidence", JsonNode::string(field.confidence.as_str())),
        ("notes", jstr(&field.notes)),
    ])
}

/// `linkJson`
pub fn link_json(link: &LinkRecord) -> JsonNode {
    JsonNode::object(vec![
        ("text", jstr(&link.text)),
        ("raw_url", jstr(&link.raw_url)),
        ("url", jstr(&link.url)),
        ("title", jstr(&link.title)),
        (
            "rel",
            JsonNode::array(link.rel.iter().map(|item| jstr(item)).collect()),
        ),
    ])
}

/// `entityJson`
pub fn entity_json(entity: &ParsedEntity) -> JsonNode {
    let mut fields = JsonNode::object(Vec::new());
    for (key, value) in entity.fields.iter_slots() {
        fields.set(key, field_json(value));
    }
    let links = JsonNode::array(entity.links.iter().map(link_json).collect());
    let relationships = JsonNode::array(
        entity
            .relationships
            .iter()
            .map(|relation| {
                JsonNode::object(vec![
                    ("source_type", jstr(&relation.source_type)),
                    ("target_type", jstr(&relation.target_type)),
                    ("url", jstr(&relation.url)),
                    ("label", jstr(&relation.label)),
                ])
            })
            .collect(),
    );
    JsonNode::object(vec![
        ("entity_type", jstr(&entity.entity_type)),
        ("schema_version", jstr(&entity.schema_version)),
        ("source_url", jstr(&entity.source_url)),
        ("canonical_url", jstr(&entity.canonical_url)),
        ("retrieved_at", jstr(&entity.retrieved_at)),
        ("content_hash", jstr(&entity.content_hash)),
        ("fields", fields),
        ("raw_fields", entity.raw_fields.clone()),
        ("links", links),
        ("relationships", relationships),
        (
            "parse_warnings",
            JsonNode::array(entity.warnings.iter().map(|item| jstr(item)).collect()),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_format_and_calendar() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_000), (2024, 10, 4));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        let now = now_utc();
        assert_eq!(now.len(), 20);
        assert_eq!(now[4], b'-');
        assert_eq!(now[10], b'T');
        assert_eq!(now[19], b'Z');
    }

    #[test]
    fn field_json_keeps_its_key_order() {
        let text = String::from_utf8(crate::port::json::pretty(&field_json(&empty_field(
            b"u", b"s",
        ))))
        .expect("utf8");
        let keys = [
            "\"value\"",
            "\"raw_value\"",
            "\"source_url\"",
            "\"selector\"",
            "\"provenance\"",
            "\"confidence\"",
            "\"notes\"",
        ];
        let mut last = 0;
        for key in keys {
            let position = text.find(key).unwrap_or(usize::MAX);
            assert!(position >= last, "{key} out of order in {text}");
            last = position;
        }
        assert!(text.contains("\"provenance\": \"unavailable\""));
        assert!(text.contains("\"confidence\": \"low\""));
        assert!(text.contains("\"value\": null"));
    }

    #[test]
    fn entity_json_iterates_fields_in_slot_order() {
        let mut entity = ParsedEntity {
            entity_type: b"artist".to_vec(),
            schema_version: ParsedEntity::schema_version(),
            source_url: b"u".to_vec(),
            canonical_url: b"u".to_vec(),
            retrieved_at: b"t".to_vec(),
            content_hash: b"h".to_vec(),
            fields: SlotTable::new(),
            raw_fields: JsonNode::object(Vec::new()),
            links: Vec::new(),
            relationships: Vec::new(),
            warnings: Vec::new(),
        };
        for key in [b"name".as_slice(), b"country_of_origin", b"themes"] {
            entity.fields.insert(key.to_vec(), empty_field(b"u", key));
        }
        assert!(entity.has_field(b"name"));
        assert!(entity.field(b"missing").is_none());
        let text =
            String::from_utf8(crate::port::json::pretty(&entity_json(&entity))).expect("utf8");
        let first = text
            .find("\"country_of_origin\"")
            .expect("country_of_origin");
        let second = text.find("\"themes\"").expect("themes");
        let third = text.find("\"name\"").expect("name");
        assert!(first < second && second < third);
        let entity_keys = [
            "\"entity_type\"",
            "\"schema_version\"",
            "\"source_url\"",
            "\"canonical_url\"",
            "\"retrieved_at\"",
            "\"content_hash\"",
            "\"fields\"",
            "\"raw_fields\"",
            "\"links\"",
            "\"relationships\"",
            "\"parse_warnings\"",
        ];
        let mut last = 0;
        for key in entity_keys {
            let position = text.find(key).unwrap_or(usize::MAX);
            assert!(position >= last, "{key} out of order");
            last = position;
        }
    }

    #[test]
    fn normalized_fields_and_links_serialize() {
        let field = normalized_field(
            jstr(b"2004"),
            jstr(b"Formed in 2004"),
            b"u",
            b"#x",
            Confidence::Medium,
            b"note",
        );
        assert_eq!(field.provenance.as_str(), "normalized");
        assert_eq!(field.confidence.as_str(), "medium");
        let link = LinkRecord {
            text: b"t".to_vec(),
            raw_url: b"r".to_vec(),
            url: b"h".to_vec(),
            title: b"ti".to_vec(),
            rel: vec![b"nofollow".to_vec()],
        };
        let text = String::from_utf8(crate::port::json::pretty(&link_json(&link))).expect("utf8");
        assert_eq!(
            text,
            "{\n  \"text\": \"t\",\n  \"raw_url\": \"r\",\n  \"url\": \"h\",\n  \"title\": \"ti\",\n  \"rel\": [\n    \"nofollow\"\n  ]\n}"
        );
    }
}
