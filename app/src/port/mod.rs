//! The `metallum` engine.
//!
//! `run` answers every command.

use std::ffi::OsString;
use std::process::ExitCode;

pub mod advanced_search;
pub mod advanced_search_endpoint;
pub mod advanced_search_rows;
pub mod args;
pub mod capabilities;
pub mod capabilities_discography;
pub mod capabilities_lyrics;
pub mod capabilities_media;
pub mod capabilities_rows;
pub mod capabilities_section;
pub mod cli;
pub mod collect;
pub mod collect_entity;
pub mod collect_network;
pub mod command_specs;
pub mod commands;
pub mod commands_capabilities;
pub mod commands_entity;
pub mod commands_search;
pub mod commands_store;
pub mod config;
pub mod config_policy;
pub mod crawl;
pub mod datasets;
pub mod diff;
pub mod discovery;
pub mod dom;
pub mod entity;
pub mod entity_service;
pub mod entity_table_0;
pub mod entity_table_1;
pub mod entity_table_2;
pub mod entity_table_3;
pub mod entity_table_4;
pub mod entity_table_5;
pub mod entity_types;
pub mod expand;
pub mod exporter;
pub mod fetch;
pub mod fetch_budget;
pub mod fetch_cache;
pub mod fetch_curl;
pub mod fetch_download;
pub mod fetch_lock;
pub mod fetch_robots;
pub mod html_parse;
pub mod html_tags;
pub mod http_errors;
pub mod http_render;
pub mod http_server;
pub mod http_v1;
pub mod join;
pub mod json;
pub mod json_lexer;
pub mod json_parse;
pub mod label_section;
pub mod node;
pub mod normalize;
pub mod output;
pub mod pack_builtin;
pub mod pack_declarative;
pub mod pack_export;
pub mod pack_util;
pub mod parsers;
pub mod parsers_album;
pub mod parsers_entity;
pub mod parsers_label;
pub mod paths;
pub mod query;
pub mod query_ast;
pub mod query_parse;
pub mod render;
pub mod render_packs;
pub mod render_table;
pub mod render_text;
pub mod schema;
pub mod search;
pub mod search_resolve;
pub mod search_result;
#[cfg(test)]
pub mod search_test_support;
pub mod selector;
pub mod slot_set;
pub mod slot_table;
pub mod source;
pub mod sqlite;
pub mod storage;
#[cfg(test)]
pub mod store_test_support;
pub mod templates;
pub mod templates_cond;
pub mod templates_engine;
pub mod types;
pub mod usage;
pub mod validate;
pub mod watch;
pub mod xml_node;
pub mod xml_parse;

pub fn run(argv: &[OsString]) -> ExitCode {
    let args: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    cli::run(&args)
}
