//! `collect_network.rs`: section selection, the plan, the entity helpers and the
//! `runCollect` dispatch.

use super::*;
use crate::port::collect_entity::collect_entity;
use crate::port::search_test_support::{denied_fetcher, options};

fn sections(options: &[(&str, &str)]) -> Vec<String> {
    selected_sections(&options_map(options))
        .iter_slots()
        .map(|section| String::from_utf8_lossy(section).into_owned())
        .collect()
}

fn options_map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    options(pairs)
}

#[test]
fn no_section_flag_means_members() {
    assert_eq!(sections(&[]), vec!["members"]);
    assert_eq!(sections(&[("profile", "normal")]), vec!["members"]);
    assert_eq!(sections(&[("profile", "minimal")]), vec!["members"]);
}

#[test]
fn the_flags_select_in_slot_order() {
    // `collect band … --albums --lyrics` prints ["lyrics", "albums"].
    assert_eq!(
        sections(&[("albums", "true"), ("lyrics", "true")]),
        vec!["lyrics", "albums"]
    );
    assert_eq!(
        sections(&[
            ("members", "true"),
            ("albums", "true"),
            ("reviews", "true"),
            ("similar", "true"),
            ("links", "true"),
            ("lyrics", "true")
        ])
        .len(),
        6
    );
}

#[test]
fn the_complete_profile_and_the_overrides() {
    assert_eq!(sections(&[("profile", "complete")]).len(), 6);
    assert!(sections(&[("profile", "complete")]).contains(&"albums".to_string()));
    assert_eq!(
        sections(&[("profile", "complete"), ("exclude", "links, lyrics")]).len(),
        4
    );
    assert_eq!(sections(&[("include", "albums")]), vec!["albums"]);
    let with_include = sections(&[("members", "true"), ("include", "links")]);
    assert_eq!(with_include.len(), 2);
    assert!(with_include.contains(&"members".to_string()));
    // Whitespace around a name is stripped, empty names are dropped.
    assert_eq!(sections(&[("include", " albums , ,links")]).len(), 2);
}

#[test]
fn entity_helpers_read_the_envelope_fields() {
    let entity = JsonNode::object(vec![(
        "fields",
        JsonNode::object(vec![
            (
                "name",
                JsonNode::object(vec![("value", JsonNode::string(b"Death"))]),
            ),
            (
                "formed_in",
                JsonNode::object(vec![("value", JsonNode::int(1983))]),
            ),
        ]),
    )]);
    assert_eq!(entity_field_value(&entity, "name"), b"Death".to_vec());
    assert_eq!(entity_field_value(&entity, "formed_in"), Vec::<u8>::new());
    assert_eq!(entity_field_value(&entity, "missing"), Vec::<u8>::new());
    assert_eq!(
        entity_field_value(&JsonNode::Null, "name"),
        Vec::<u8>::new()
    );
    let resolved = JsonNode::object(vec![(
        "resolution",
        JsonNode::object(vec![(
            "entity",
            JsonNode::object(vec![("url", JsonNode::string(b"https://u/1"))]),
        )]),
    )]);
    assert_eq!(entity_url_of(&resolved), b"https://u/1".to_vec());
    let carried = JsonNode::object(vec![(
        "entity",
        JsonNode::object(vec![
            ("source_url", JsonNode::string(b"https://s/1")),
            ("url", JsonNode::string(b"https://u/1")),
        ]),
    )]);
    assert_eq!(entity_url_of(&carried), b"https://s/1".to_vec());
    assert_eq!(entity_url_of(&JsonNode::Null), Vec::<u8>::new());
    assert_eq!(json_str(&carried, "missing", "fallback"), "fallback");
    assert_eq!(
        json_str(&JsonNode::object(vec![("k", JsonNode::int(1))]), "k", "f"),
        "f"
    );
}

#[test]
fn a_denied_resolution_keeps_the_envelope_and_renames_the_operation() {
    let mut fetcher = denied_fetcher();
    let request = CollectRequest {
        kind: "band".to_string(),
        identifier: "Death".to_string(),
        sections: selected_sections(&options_map(&[("plan", "true")])),
        max_depth: 1,
        profile: String::new(),
        dry_run: false,
        refresh: false,
        no_cache: false,
        plan_only: true,
    };
    let value = collect_entity(&mut fetcher, &request).expect("an envelope");
    assert_eq!(value.get("ok"), Some(&JsonNode::boolean(false)));
    assert_eq!(
        value.get("operation").and_then(JsonNode::as_str),
        Some(b"collect_band".as_slice())
    );
    // The denied search comes back as its own envelope, only renamed.
    assert_eq!(
        value.get("skip_reason").and_then(JsonNode::as_str),
        Some(b"domain_not_allowed".as_slice())
    );
}

#[test]
fn run_collect_dispatches_on_the_kind_and_the_argument_count() {
    // One argument: file mode, whatever the first word is.
    let error = run_collect(&["band".to_string()], &options_map(&[("profile", "flat")]))
        .expect_err("file mode");
    assert_eq!(error, "cannot open: band");
    // A missing file in file mode is the `cannot open` error, not a fetch.
    let error = run_collect(
        &["héllo wörld".to_string(), "https://x/1".to_string()],
        &options_map(&[]),
    )
    .expect_err("file mode");
    assert_eq!(error, "cannot open: héllo wörld");
    // A network kind never reads the identifier as a path.
    let mut fetcher = denied_fetcher();
    let request = CollectRequest {
        kind: "member".to_string(),
        identifier: "someone".to_string(),
        sections: selected_sections(&options_map(&[])),
        max_depth: 1,
        profile: String::new(),
        dry_run: false,
        refresh: false,
        no_cache: false,
        plan_only: false,
    };
    let value = collect_entity(&mut fetcher, &request).expect("an envelope");
    assert_eq!(
        value.get("operation").and_then(JsonNode::as_str),
        Some(b"collect_member".as_slice())
    );
}
