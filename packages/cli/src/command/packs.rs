// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Typed CLI command-pack discovery.
//!
//! Commands stay on `clap` for parsing, but discovery and search use
//! `montrs-command` so agents and command palettes get one deterministic,
//! case-insensitive view of every command — top level and nested — grouped
//! into packs.

use crate::MontrsCli;
use clap::CommandFactory;
use montrs_command::{Command, CommandRegistry};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackCommand {
    pub id: String,
    pub name: String,
    pub pack: String,
    pub about: String,
}

/// Map a CLI command to its pack. Every existing command remains reachable;
/// packs only classify them for discovery.
pub fn pack_for(name: &str) -> &'static str {
    match name {
        "agent" | "mcp" => "agent",
        "generate" | "sketch" | "expand" | "ui" | "add" | "new" => "authoring",
        "bench" | "test" | "e2e" | "verify" | "fmt" | "spec" => "quality",
        "install" | "upgrade" | "env" | "lock" | "activate" | "deactivate"
        | "reshim" | "completions" => "tooling",
        _ => "core",
    }
}

/// Register `command` and every nested subcommand under `pack`.
///
/// `path` holds the command names from the top-level command down to
/// `command`, so a nested command gets the id `agent.prdoc.generate` and the
/// invocable name `agent prdoc generate`.
fn walk(
    registry: &mut CommandRegistry,
    details: &mut BTreeMap<String, PackCommand>,
    command: &clap::Command,
    pack: &str,
    path: &mut Vec<String>,
) {
    if command.is_hide_set() {
        return;
    }
    path.push(command.get_name().to_string());
    let id = format!("{pack}.{}", path.join("."));
    let name = path.join(" ");
    let about = command
        .get_about()
        .map(|about| about.to_string())
        .unwrap_or_default();

    let mut entry = Command::new(id.clone(), name.clone());
    for alias in command.get_aliases() {
        entry.keywords.push(alias.to_string());
    }
    for segment in path.iter() {
        entry.keywords.push(segment.to_ascii_lowercase());
    }
    for word in about.split_whitespace().take(10) {
        let clean: String =
            word.chars().filter(|ch| ch.is_alphanumeric()).collect();
        if clean.len() > 2 {
            entry.keywords.push(clean.to_ascii_lowercase());
        }
    }
    registry.register(entry);
    details.insert(
        id.clone(),
        PackCommand {
            id,
            name,
            pack: pack.to_string(),
            about,
        },
    );

    for subcommand in command.get_subcommands() {
        walk(registry, details, subcommand, pack, path);
    }
    path.pop();
}

/// Build the deterministic command list, optionally filtered by pack/query.
pub fn collect(
    query: Option<String>,
    pack: Option<String>,
) -> Vec<PackCommand> {
    let cli = MontrsCli::command();
    let mut registry = CommandRegistry::default();
    let mut details: BTreeMap<String, PackCommand> = BTreeMap::new();
    let mut path = Vec::new();
    for subcommand in cli.get_subcommands() {
        let command_pack = pack_for(subcommand.get_name());
        if let Some(filter) = pack.as_deref()
            && !filter.eq_ignore_ascii_case(command_pack)
        {
            continue;
        }
        walk(
            &mut registry,
            &mut details,
            subcommand,
            command_pack,
            &mut path,
        );
    }

    let ids: Vec<String> = match query.as_deref().map(str::trim) {
        Some(query) if !query.is_empty() => registry
            .search(query)
            .into_iter()
            .map(|command| command.id.clone())
            .collect(),
        _ => registry
            .commands()
            .iter()
            .map(|command| command.id.clone())
            .collect(),
    };
    ids.into_iter()
        .filter_map(|id| details.get(&id).cloned())
        .collect()
}

pub fn run(
    query: Option<String>,
    pack: Option<String>,
    json: bool,
) -> anyhow::Result<String> {
    let results = collect(query, pack);
    if json {
        return Ok(format!("{}\n", serde_json::to_string_pretty(&results)?));
    }
    let mut out = String::new();
    out.push_str(&format!("{} command(s)\n", results.len()));
    for command in results {
        out.push_str(&format!(
            "- [{}] {} — {}\n",
            command.pack,
            command.name,
            command.about.trim()
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_cover_core_and_agent_commands() {
        let all = collect(None, None);
        assert!(all.iter().any(|c| c.pack == "core" && c.name == "build"));
        assert!(all.iter().any(|c| c.pack == "agent" && c.name == "agent"));
        assert!(all.iter().any(|c| c.pack == "agent" && c.name == "mcp"));
    }

    #[test]
    fn nested_subcommands_are_discoverable() {
        let all = collect(None, None);
        assert!(all.iter().any(|c| c.name == "agent check"));
        assert!(all.iter().any(|c| c.id.matches('.').count() >= 2));
        let found = collect(Some("check".into()), None);
        assert!(found.iter().any(|c| c.name == "agent check"));
    }

    #[test]
    fn pack_and_query_filters_are_deterministic() {
        let agent = collect(None, Some("agent".into()));
        assert!(!agent.is_empty());
        assert!(agent.iter().all(|c| c.pack == "agent"));
        assert!(agent.iter().any(|c| c.name == "agent check"));
        let found = collect(Some("age".into()), None);
        assert!(found.iter().any(|c| c.name == "agent"));
        let again = collect(Some("age".into()), None);
        assert_eq!(found, again);
    }
}
