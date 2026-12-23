//! Command discovery reads the parser and measured result index. Examples
//! are checked against the parser without running the commands they describe.
use crate::{Action, Cli, find};
use anyhow::{Context, Result, ensure};
use clap::{Arg, Command, CommandFactory, FromArgMatches};
use serde_json::{Value, json};
use std::{any::TypeId, fmt::Write, path::PathBuf};

const EXAMPLES: &[(&str, &[&str])] = &[
    (
        "learn",
        &[
            "guide",
            "lang",
            "lang search lowpass",
            "lang describe binMag",
            "lang list --context measure",
            "lang complete Sound.mud --at 1:1",
            "commands --category audio",
            "search loudness",
            "describe bench --full",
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
            "try Sound.mud --expr input --compare --bench",
        ],
    ),
    (
        "audio",
        &[
            "render generate demo --out dry.wav",
            "render Sound.mud --input dry.wav --out wet.wav",
            "render audition Sound.mud",
            "render listen wet.wav --out clip.wav",
            "render focus wet.wav --offset 0.2",
            "analyze wet.wav",
            "analyze spectrum wet.wav --hz 1000",
            "analyze spectrogram dry.wav --against wet.wav --channel stereo --diff --plot out/pair.png",
            "analyze response Sound.mud --hz 1000",
            "analyze harmonics wet.wav --freq 1000",
            "analyze compare dry.wav wet.wav",
            "analyze probe Sound.mud --hz 1000",
            "analyze sweep Sound.mud --vary amount=0,0.5,1",
            "analyze decay wet.wav --rt60",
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

// Resolve local defaults only when showing native build help. In particular,
// constructing the search catalog must not require an installation or a HOME.
fn build_help(cmd: Command) -> Command {
    let settings = || -> Result<String> {
        let sdk = crate::sdk::toolchain()?;
        let cache = crate::native::cache_dir()?;
        let jobs = crate::toolchain::Build::new(None, false)?.jobs;
        let installed = crate::toolchain::installed(&sdk);
        let next = if installed && !cfg!(target_os = "macos") {
            "mud doctor to check system CMake"
        } else {
            crate::toolchain::next_step(installed)
        };
        Ok(format!(
            "SDK    {}  (MUD_TOOLS_DIR)\nCache  {}  (MUD_CACHE)\nJobs   {jobs} by default\nNext   {next}",
            sdk.display(),
            cache.display()
        ))
    };
    let mut footer = settings().unwrap_or_else(|e| format!("Build defaults unavailable. {e}"));
    if let Some(help) = cmd.get_after_help() {
        let _ = write!(footer, "\n\n{help}");
    }
    cmd.after_help(footer)
}

// Point directly to the same command in the offline reference. Keep this
// footer out of describe --full, which already includes the example.
fn help_link(cmd: Command, parent: &str) -> Command {
    if cmd.is_hide_set() {
        return cmd;
    }
    let name = format!("{parent}{}", cmd.get_name());
    let mut footer = cmd
        .get_after_help()
        .map(|help| format!("{help}\n\n"))
        .unwrap_or_default();
    let _ = write!(footer, "Usage and example    mud describe {name}");
    let prefix = format!("{name} ");
    cmd.after_help(footer)
        .mut_subcommands(|child| help_link(child, &prefix))
}

pub fn parse() -> clap::error::Result<Cli> {
    // Offer topic discovery on usage errors too. Keep the command signature
    // in the machine-readable catalog free of explanatory prose.
    let mut cmd = Cli::command().mut_subcommand("guide", |guide| guide.override_usage(
        "mud guide [OPTIONS]\n\nFor one topic use mud search --docs WORDS. For a command use mud describe COMMAND."
    ));
    if std::env::args_os()
        .skip(1)
        .any(|arg| arg == "--help" || arg == "-h" || arg == "help")
    {
        cmd = cmd
            .mut_subcommands(|child| help_link(child, ""))
            .mut_subcommand("build", |build| build.defer(build_help));
    }
    Cli::from_arg_matches_mut(&mut cmd.try_get_matches()?)
}

pub(super) fn entries(
    cli: &Command,
) -> impl Iterator<Item = (&'static str, &'static str, &'static str)> + '_ {
    EXAMPLES.iter().flat_map(move |&(group, examples)| {
        examples.iter().map(move |&example| {
            let mut name = example.split_ascii_whitespace().next().unwrap();
            // A required subcommand (ci build) also illustrates its parent.
            if let Some(cmd) = cli.find_subcommand(name)
                && !cmd.is_subcommand_required_set()
                && let Some(second) = example.split_ascii_whitespace().nth(1)
                && cmd.find_subcommand(second).is_some()
            {
                name = &example[..name.len() + 1 + second.len()];
            }
            (group, name, example)
        })
    })
}

pub(super) fn lookup<'a>(root: &'a Command, path: &str) -> Option<&'a Command> {
    path.split_ascii_whitespace()
        .try_fold(root, |cmd, n| cmd.find_subcommand(n))
}

fn summary(cmd: &Command) -> String {
    cmd.get_about().map(ToString::to_string).unwrap_or_default()
}

pub fn commands(category: Option<&str>, full: bool) -> Result<Value> {
    let mut cli = Cli::command();
    cli.build();
    let mut rows = vec![];
    for (group, name, example) in entries(&cli) {
        if !full && name.contains(' ') {
            continue;
        }
        if category.is_some_and(|filter| !filter.eq_ignore_ascii_case(group)) {
            continue;
        }
        let cmd = lookup(&cli, name).context("Missing command definition")?;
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
                    .filter(|_| a.get_action().takes_values())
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
        if name == "build" {
            command = build_help(command);
        }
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
    let (group, _, example) = entries(&cli)
        .find(|&(_, n, _)| n == name)
        .or_else(|| entries(&cli).find(|&(_, n, _)| n == first))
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
            out.push_str("\n\nUse mud describe COMMAND for usage, an example and result fields.");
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
                    flags.iter().map(string).collect::<Vec<_>>().join(" ")
                );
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
                // Keep the first screen useful even for commands with hundreds
                // of fields. Alphabetical truncation hid rms, peak and timing.
                let name = string(&v["name"]);
                let fields = match name {
                    "analyze" => "rms,peak,lufs,true_peak_dbtp,clipped_samples,correlation",
                    "analyze compare" => "difference_peak,difference_rms,correlation",
                    "analyze spectrum" => "hz,dbfs",
                    "render" => "metrics.rms,metrics.peak,latency_samples,faults",
                    "bench" => {
                        "mean_budget_pct,p999_budget_pct,max_budget_pct,deadline_misses,faults"
                    }
                    _ => "",
                };
                if fields.is_empty() {
                    let _ = writeln!(
                        out,
                        "Results  {}",
                        keys.iter()
                            .take(12)
                            .map(string)
                            .collect::<Vec<_>>()
                            .join(" ")
                    );
                } else {
                    let _ = writeln!(out, "Select   --fields {fields}");
                }
                if !fields.is_empty() || keys.len() > 12 {
                    let _ = writeln!(out, "Find     mud search {name} FIELD");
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
        for (_, name, example) in entries(&cli) {
            assert!(documented.insert(name));
            Cli::try_parse_from(std::iter::once("mud").chain(example.split_ascii_whitespace()))
                .unwrap_or_else(|e| panic!("{example}: {e}"));
        }
        for cmd in cli.get_subcommands().filter(|cmd| !cmd.is_hide_set()) {
            for child in cmd.get_subcommands().filter(|cmd| !cmd.is_hide_set()) {
                let name = format!("{} {}", cmd.get_name(), child.get_name());
                let spec = describe(&name, false).unwrap();
                let example = string(&spec["example"]);
                let prefix = format!("mud {name}");
                assert!(
                    example == prefix || example.starts_with(&format!("{prefix} ")),
                    "{name} returned {example}"
                );
            }
        }
        assert_eq!(
            public,
            documented
                .into_iter()
                .filter(|n| !n.contains(' '))
                .collect()
        );
    }
}
