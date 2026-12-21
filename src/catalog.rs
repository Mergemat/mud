//! Command discovery reads the parser and measured result index. Examples
//! are checked against the parser without running the commands they describe.
use crate::{Action, Cli, find};
use anyhow::{Context, Result, ensure};
use clap::{Arg, Command, CommandFactory};
use serde_json::{Value, json};
use std::{any::TypeId, fmt::Write, path::PathBuf};

const EXAMPLES: &[(&str, &[&str])] = &[
    (
        "learn",
        &[
            "guide spectral",
            "examples show spectral",
            "lang describe binMag",
            "commands --category audio",
            "search loudness",
            "describe bench --full",
            "find spectral peaks",
        ],
    ),
    (
        "start",
        &[
            "init Glow",
            "new Echo.mud",
            "doctor",
            "setup",
            "update --check",
            "self-install",
        ],
    ),
    (
        "source",
        &[
            "check Sound.mud",
            "inspect Sound.mud --fields workload",
            "explain Sound.mud --rate 48000 --block 64",
            "symbols Sound.mud",
            "graph Sound.mud",
            "affected Sound.mud amount",
            "references Sound.mud amount",
            "edit Sound.mud output --expr input",
            "try Sound.mud --expr tanh(input) --compare --bench",
        ],
    ),
    (
        "audio",
        &[
            "generate demo --out dry.wav",
            "render Sound.mud --input dry.wav --out wet.wav",
            "audition Sound.mud",
            "listen wet.wav --out clip.wav",
            "focus wet.wav --offset 0.2",
            "analyze wet.wav",
            "spectrum wet.wav --hz 1000",
            "spectrogram wet.wav --plot out/map.svg",
            "response Sound.mud --hz 1000",
            "harmonics wet.wav --freq 1000",
            "compare dry.wav wet.wav",
            "probe Sound.mud --hz 1000",
            "sweep Sound.mud --vary amount=0,0.5,1",
            "decay wet.wav --rt60",
            "test Sound.mud",
            "bench Sound.mud --rate 48000 --block 64 --automate",
        ],
    ),
    (
        "product",
        &[
            "snapshot Sound.mud --out out/editor.png",
            "web Sound.mud --out out/player.html",
            "build Sound.mud",
            "package Sound.mud",
            "validate Sound.mud --editor",
            "rehearse Sound.mud --capture out/take",
            "portable Sound.mud --out out/cmake",
            "ci build Sound.mud",
            "ui Sound.mud --out MUD.d.ts",
        ],
    ),
    ("tools", &["serve", "lsp"]),
];

fn entries() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    EXAMPLES.iter().flat_map(|&(group, examples)| {
        examples.iter().map(move |&example| {
            (
                group,
                example.split_ascii_whitespace().next().unwrap(),
                example,
            )
        })
    })
}

fn summary(cmd: &Command) -> String {
    cmd.get_about().map(ToString::to_string).unwrap_or_default()
}

pub fn commands(category: Option<&str>, full: bool) -> Result<Value> {
    let mut cli = Cli::command();
    cli.build();
    let mut rows = vec![];
    for (group, name, example) in entries() {
        if category.is_some_and(|filter| !filter.eq_ignore_ascii_case(group)) {
            continue;
        }
        let cmd = cli
            .find_subcommand(name)
            .context("Missing command definition")?;
        rows.push(if full {
            spec(cmd, name, group, example, true)?
        } else {
            json!({"name":name,"category":group})
        });
    }
    ensure!(
        !rows.is_empty(),
        "Unknown category. Run mud commands to list the categories."
    );
    Ok(json!({"count":rows.len(), "commands":rows}))
}

pub fn search(words: &[String]) -> Result<Value> {
    let query = words.join(" ").trim().to_ascii_lowercase();
    ensure!((2..=256).contains(&query.len()), "Use mud search WORDS");
    let keys = query
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>();
    ensure!(!keys.is_empty(), "Use mud search WORDS");
    let cli = Cli::command();
    let mut hits = vec![];
    for (group, name, example) in entries() {
        let cmd = cli
            .find_subcommand(name)
            .context("Missing command definition")?;
        let about = summary(cmd);
        let mut text = format!("{group} {about}");
        for arg in cmd
            .get_arguments()
            .filter(|a| !a.is_global_set() && !a.is_hide_set())
        {
            let Some(flag) = arg.get_long() else { continue };
            let help = arg.get_help().map(ToString::to_string).unwrap_or_default();
            let _ = write!(text, " {flag} {help}");
        }
        let rank = find::score(&query, &keys, name, &text);
        if rank > 0 {
            let hit = json!({"name":name,"category":group,"summary":about,"example":format!("mud {example}")});
            hits.push((rank, hit));
        }
    }
    hits.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    let rows = hits.into_iter().map(|(_, row)| row).collect::<Vec<_>>();
    Ok(json!({"query":query,"count":rows.len(),"matches":rows}))
}

fn parameter(a: &Arg) -> Value {
    let parser = a.get_value_parser();
    let id = parser.type_id();
    let choices = a.get_possible_values();
    let kind = if !a.get_action().takes_values() {
        "flag"
    } else if !choices.is_empty() {
        "choice"
    } else if id == TypeId::of::<PathBuf>() {
        "path"
    } else if id == TypeId::of::<f32>() || id == TypeId::of::<f64>() {
        "number"
    } else if id == TypeId::of::<usize>()
        || id == TypeId::of::<u32>()
        || id == TypeId::of::<u64>()
        || id == TypeId::of::<i32>()
    {
        "integer"
    } else {
        "text"
    };
    let name = a
        .get_long()
        .map(|flag| format!("--{flag}"))
        .unwrap_or_else(|| a.get_id().to_string());
    let mut v = json!({"name":name,"type":kind,"required":a.is_required_set(),
        "help":a.get_help().map(ToString::to_string).unwrap_or_default()});
    if let Some(default) = a.get_default_values().first() {
        v["default"] = json!(default.to_string_lossy());
    }
    if !choices.is_empty() {
        v["choices"] = json!(choices.iter().map(|x| x.get_name()).collect::<Vec<_>>());
    }
    if matches!(a.get_action(), clap::ArgAction::Append) {
        v["repeatable"] = json!(true);
    }
    v
}

fn spec(cmd: &Command, name: &str, group: &str, example: &str, full: bool) -> Result<Value> {
    let mut command = cmd.clone();
    let usage = command.render_usage().to_string();
    let mut spec = json!({"name":name,"category":group,"signature":usage.trim_start_matches("Usage: "),
        "summary":summary(cmd),"example":format!("mud {example}")});
    let options = cmd
        .get_arguments()
        .filter(|a| !a.is_global_set() && !a.is_hide_set() && a.get_id() != "help")
        .filter_map(|a| {
            a.get_long().map(|flag| {
                let hint = a
                    .get_default_values()
                    .first()
                    .map(|v| format!("={}", v.to_string_lossy()))
                    .unwrap_or_default();
                format!("--{flag}{hint}")
            })
        })
        .collect::<Vec<_>>();
    if !options.is_empty() {
        spec["options"] = json!(options);
    }
    if let Some(fields) = find::selectors(name, if full { "*" } else { "fields" })? {
        let rows = fields["matches"].as_array().unwrap();
        spec["result_keys"] = json!(
            rows.iter()
                .filter_map(|r| r["path"].as_str())
                .filter(|s| !s.contains('.'))
                .collect::<Vec<_>>()
        );
        if full {
            spec["result_fields"] = fields["matches"].clone();
        }
    }
    if full {
        spec["parameters"] = json!(
            cmd.get_arguments()
                .filter(|a| !a.is_hide_set() && a.get_id() != "help")
                .map(parameter)
                .collect::<Vec<_>>()
        );
        spec["help"] = json!(command.render_long_help().to_string());
    } else {
        spec["more"] = json!(format!("mud describe {name} --full"));
    }
    Ok(spec)
}

pub fn describe(name: &str, full: bool) -> Result<Value> {
    let mut cli = Cli::command();
    cli.build();
    let mut parts = name.split_ascii_whitespace();
    let first = parts.next().context("Use mud describe COMMAND")?;
    if let Some(entry) = mud::language::lookup(name)
        && cli.find_subcommand(first).is_none()
    {
        anyhow::bail!(
            "'{}' is a DSP symbol. Use mud lang describe {}.",
            entry.name,
            entry.name
        );
    }
    let (group, _, example) = entries()
        .find(|&(_, n, _)| n == first)
        .context("Unknown command. Run mud commands or mud search WORDS.")?;
    let mut cmd = &cli;
    for part in name.split_ascii_whitespace() {
        cmd = cmd
            .find_subcommand(part)
            .filter(|c| c.get_name() != "help")
            .context("Unknown command. Run mud commands.")?;
    }
    spec(cmd, name, group, example, full)
}

pub fn errors() -> Value {
    let mut rows = vec![];
    for line in include_str!("diagnostics.tsv").lines() {
        let mut cols = line.split('\t');
        let codes = cols.next().unwrap();
        let meaning = cols.next().unwrap();
        let fix = cols.next().unwrap();
        for code in codes.split_whitespace() {
            rows.push(
                json!({"code":code, "meaning":meaning,"fix":fix,"retry_without_changes":false}),
            );
        }
    }
    json!({"exit_code":1,"shape":"--json writes {ok:false,error:{code,message}} to stderr. Source errors also identify file, line and column.",
        "retry":"Correct the cause before retrying. Recheck existing outputs before rerunning a build or installation.",
        "errors":rows})
}

fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

pub fn format(action: &Action, v: &Value) -> String {
    let mut out = String::new();
    match action {
        Action::Commands { .. } => {
            let mut last = "";
            for row in v["commands"].as_array().unwrap() {
                let group = string(&row["category"]);
                if group != last {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    let _ = write!(out, "{group:9}");
                    last = group;
                }
                if let Some(about) = row["summary"].as_str() {
                    let _ = write!(out, "\n  {:14} {about}", string(&row["name"]));
                } else {
                    let _ = write!(out, " {}", string(&row["name"]));
                }
            }
        }
        Action::Search { .. } => {
            for row in v["matches"].as_array().unwrap() {
                let _ = writeln!(
                    out,
                    "{:<14} {:<9} {}",
                    string(&row["name"]),
                    string(&row["category"]),
                    string(&row["summary"])
                );
            }
            if out.is_empty() {
                out.push_str(
                    "No matching commands. Try mud find WORDS for DSP symbols and guide sections.",
                );
            }
        }
        Action::Describe { errors: true, .. } => {
            let _ = writeln!(
                out,
                "{}\nExit code 1. {}",
                string(&v["shape"]),
                string(&v["retry"])
            );
            for line in include_str!("diagnostics.tsv").lines() {
                let _ = write!(out, "\n\n{}", line.replace('\t', "\n  "));
            }
        }
        Action::Describe { .. } => {
            if let Some(help) = v["help"].as_str() {
                out.push_str(help);
            } else {
                let _ = writeln!(
                    out,
                    "{}\n{}",
                    string(&v["signature"]),
                    string(&v["summary"])
                );
            }
            if v.get("help").is_none()
                && let Some(flags) = v["options"].as_array()
            {
                let _ = write!(
                    out,
                    "\nOptions  {}",
                    flags
                        .iter()
                        .take(8)
                        .map(string)
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                if flags.len() > 8 {
                    let _ = write!(out, "  +{} more", flags.len() - 8);
                }
            }
            let _ = writeln!(out, "\nExample  {}", string(&v["example"]));
            if let Some(fields) = v["result_fields"].as_array() {
                out.push_str("\nMeasured result fields\n");
                for row in fields {
                    let _ = writeln!(
                        out,
                        "  {}  {}  {}",
                        string(&row["path"]),
                        string(&row["type"]),
                        string(&row["example"])
                    );
                }
            } else if let Some(keys) = v["result_keys"].as_array() {
                let _ = writeln!(
                    out,
                    "Results  {}",
                    keys.iter()
                        .take(12)
                        .map(string)
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                if keys.len() > 12 {
                    let _ = writeln!(out, "         +{} more", keys.len() - 12);
                }
            }
            if let Some(more) = v["more"].as_str() {
                let _ = writeln!(out, "More     {more}");
            }
        }
        _ => unreachable!(),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use std::collections::BTreeSet;
    #[test]
    fn examples_parse_and_cover_the_public_cli() {
        let cli = Cli::command();
        let public = cli
            .get_subcommands()
            .filter(|c| !c.is_hide_set())
            .map(|c| c.get_name())
            .collect::<BTreeSet<_>>();
        let mut documented = BTreeSet::new();
        for (_, name, example) in entries() {
            assert!(documented.insert(name));
            Cli::try_parse_from(std::iter::once("mud").chain(example.split_ascii_whitespace()))
                .unwrap_or_else(|e| panic!("{example}: {e}"));
        }
        assert_eq!(public, documented);
    }
}
