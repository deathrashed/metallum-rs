//! `collect_entity.rs`: the `--plan` branch of the collector.

use super::*;
use crate::port::collect_network::selected_sections;
use crate::port::search_test_support::options;

fn options_map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    options(pairs)
}

#[test]
fn the_plan_lists_a_step_per_phase() {
    let discography = JsonNode::object(vec![(
        "releases",
        JsonNode::array(vec![
            JsonNode::object(vec![("url", JsonNode::string(b"https://a/1"))]),
            JsonNode::object(vec![("url", JsonNode::string(b"https://a/2"))]),
        ]),
    )]);
    let plan = collect_plan(
        "band",
        "Death",
        &selected_sections(&options_map(&[("albums", "true"), ("lyrics", "true")])),
        1,
        true,
        true,
        true,
        b"https://b/1",
        &discography,
    );
    let text = String::from_utf8(crate::port::json::pretty(&plan)).expect("utf8");
    assert!(
        text.starts_with("{\n  \"ok\": true,\n  \"operation\": \"collect_plan\","),
        "{text}"
    );
    assert!(
        text.contains("\"sections\": [\n    \"lyrics\",\n    \"albums\"\n  ]"),
        "{text}"
    );
    assert_eq!(
        plan.get("estimated_albums").and_then(JsonNode::as_int),
        Some(2)
    );
    // resolve + discography + 2 × (album, lyrics) = 6 steps.
    assert_eq!(
        plan.get("estimated_requests").and_then(JsonNode::as_int),
        Some(6)
    );
    let steps = plan
        .get("steps")
        .and_then(JsonNode::as_array)
        .expect("steps");
    assert_eq!(steps.len(), 6);
    assert_eq!(
        steps[0].get("phase").and_then(JsonNode::as_str),
        Some(b"resolve".as_slice())
    );
    assert_eq!(
        steps[0].get("target").and_then(JsonNode::as_str),
        Some(b"Death".as_slice())
    );
    assert_eq!(
        steps[2].get("target").and_then(JsonNode::as_str),
        Some(b"https://a/1".as_slice())
    );
    // No discography: only the resolve step.
    let bare = collect_plan(
        "band",
        "Death",
        &selected_sections(&options_map(&[])),
        1,
        false,
        false,
        true,
        b"https://b/1",
        &JsonNode::Null,
    );
    assert_eq!(
        bare.get("estimated_requests").and_then(JsonNode::as_int),
        Some(1)
    );
}
