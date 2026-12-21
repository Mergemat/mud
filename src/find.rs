//! Search the same declarations that drive the CLI, offline skill and measurements.
use crate::Cli;
use anyhow::{Context, Result, ensure};
use clap::CommandFactory;
use serde_json::{Value, json};

pub const SKILL: &str = include_str!("../skills/mud/SKILL.md");
pub const REFERENCES: &[(&str, &str)] = &[
    ("start.md", include_str!("../skills/mud/start.md")),
    ("language.md", include_str!("../skills/mud/language.md")),
    ("spectral.md", include_str!("../skills/mud/spectral.md")),
    ("views.md", include_str!("../skills/mud/views.md")),
    ("audio.md", include_str!("../skills/mud/audio.md")),
    ("products.md", include_str!("../skills/mud/products.md")),
    ("html.md", include_str!("../skills/mud/html.md")),
];

/// Read the exact pages shipped with this executable, even in an empty workspace.
pub fn guide(topic: Option<&str>, section: Option<&str>) -> Result<Value> {
    let overview = topic.is_none();
    let topic = topic.unwrap_or("skill").to_ascii_lowercase();
    let key = topic.strip_suffix(".md").unwrap_or(&topic);
    let (key, section) = match (key, section) {
        ("build", None) => ("products", Some("Build")),
        _ => (key, section),
    };
    let (file, page) = if key == "skill" {
        (
            "SKILL.md",
            &SKILL[SKILL.find("\n# ").context("Missing skill heading")? + 1..],
        )
    } else {
        REFERENCES
            .iter()
            .copied()
            .find(|(name, _)| name.strip_suffix(".md") == Some(key))
            .context("Unknown topic. Run mud guide --help for the list of topics.")?
    };
    let text = if let Some(title) = section {
        let (heading, body) = sections(page)
            .find(|(heading, _)| heading.eq_ignore_ascii_case(title))
            .with_context(|| {
                format!("Unknown section. Run mud guide {key} to see the headings.")
            })?;
        format!("## {heading}\n\n{body}")
    } else {
        let guide = if overview {
            page.split_once("\n## ").map_or(page, |p| p.0)
        } else {
            page
        };
        guide.trim_end().to_owned()
    };
    Ok(json!({"file":file,"text":text}))
}

fn sections(page: &str) -> impl Iterator<Item = (&str, &str)> {
    page.split("\n## ").skip(1).filter_map(|chunk| {
        let (heading, body) = chunk.split_once('\n')?;
        Some((heading.trim(), body.trim()))
    })
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
}

pub(super) fn score(query: &str, keys: &[&str], label: &str, text: &str) -> usize {
    let name = label.to_ascii_lowercase();
    let body = text.to_ascii_lowercase();
    let mut weight = 0;
    let mut matched = 0;
    for &key in keys {
        let matches = |word: &str| {
            let root = key.strip_suffix('s').unwrap_or(key);
            word == key || (root.len() >= 4 && word.starts_with(root))
        };
        weight += if words(&name).any(|word| word == key) {
            10
        } else if words(&name).any(matches) {
            7
        } else if words(&body).any(matches) {
            2
        } else {
            continue;
        };
        matched += 1;
    }
    if name == query || name.replace(' ', "-") == query {
        100 + weight
    } else if keys.len() > 1 && matched == keys.len() {
        weight + 15
    } else if keys.len() > 1 && matched == 1 && weight == 2 {
        // Ignore a lone incidental mention in a multi-word query.
        0
    } else {
        weight
    }
}

pub fn run(args: &[String]) -> Result<Value> {
    let query = args.join(" ").trim().to_ascii_lowercase();
    ensure!(
        (2..=256).contains(&query.len()),
        "use mud find WORDS or mud find COMMAND FIELD"
    );
    let cli = Cli::command();
    let parts = query.split_whitespace().collect::<Vec<_>>();
    if let [name, field] = parts.as_slice()
        && cli.find_subcommand(name).is_some()
        && let Some(result) = selectors(name, field)?
        && (result["count"] != 0 || field.contains(['.', '_']))
    {
        return Ok(result);
    }
    let mut keys = words(&query).filter(|w| w.len() > 1).collect::<Vec<_>>();
    keys.sort_unstable();
    keys.dedup();
    let score = |label: &str, text: &str| score(&query, &keys, label, text);
    let mut hits = Vec::new();
    for cmd in cli.get_subcommands() {
        let name = cmd.get_name();
        let about = cmd.get_about().map(ToString::to_string).unwrap_or_default();
        let mut best = score(name, &about);
        let mut detail = about;
        for arg in cmd.get_arguments().filter(|a| !a.is_global_set()) {
            let Some(flag) = arg.get_long() else { continue };
            let help = arg.get_help().map(ToString::to_string).unwrap_or_default();
            let rank = score(&format!("{name} {flag}"), &help);
            if rank > best {
                best = rank;
                detail = format!("--{flag}  {help}");
            }
        }
        if best > 0 {
            hits.push((best, format!("mud {name}"), detail));
        }
    }
    for &(file, doc) in REFERENCES {
        for (heading, body) in sections(doc) {
            let rank = score(heading, &format!("{file} {body}"));
            if rank > 0 {
                hits.push((rank, format!("{file}  {heading}"), String::new()));
            }
        }
    }
    // Search signatures and hover text from the same vocabulary as the LSP.
    // Keep exact symbol names prominent and avoid fabricating keyword aliases.
    for entry in mud::language::ENTRIES.values() {
        let signature = entry.signature;
        let detail = entry.description;
        let rank = score(entry.name, &format!("{signature} {detail}"));
        if rank > 0 {
            hits.push((rank + 1, signature.to_owned(), detail.to_owned()));
        }
    }
    hits.sort_by_key(|h| std::cmp::Reverse(h.0));
    let matches = hits
        .into_iter()
        .map(|(_, path, detail)| json!({"path":path,"detail":detail}))
        .collect::<Vec<_>>();
    Ok(json!({"query":query,"count":matches.len(),"matches":matches}))
}

pub(super) fn selectors(command: &str, term: &str) -> Result<Option<Value>> {
    let term = term.trim().to_ascii_lowercase().replace('-', "_");
    ensure!(
        !term.is_empty() && term.len() <= 96,
        "use a field name or 'fields'"
    );
    let mut matches = Vec::new();
    let mut known = false;
    for row in include_str!("result_fields.tsv").lines() {
        let mut cells = row.split('\t');
        if cells.next() != Some(command) {
            continue;
        }
        known = true;
        let kind = cells.next().unwrap();
        let example = cells.next().unwrap();
        for path in cells.next().unwrap().split_ascii_whitespace() {
            let key = path.to_ascii_lowercase();
            let root = term == "fields";
            if term == "*" || (root && !key.contains('.')) || (!root && key.contains(&term)) {
                let last = key.rsplit('.').next().unwrap();
                // Put a usable exact selection before a longer partial match.
                let rank = if root {
                    0
                } else if key == term {
                    1
                } else if last == term {
                    2
                } else if last.starts_with(&term) {
                    3
                } else if last.contains(&term) {
                    4
                } else {
                    5
                };
                matches.push((rank, path.matches('.').count(), path, kind, example));
            }
        }
    }
    if !known {
        return Ok(None);
    }
    matches.sort_unstable();
    let rows = matches
        .into_iter()
        .map(|(_, _, path, kind, example)| {
            let mut result = json!({"path":path,"type":kind});
            if example != "-" {
                result["example"] = json!(example);
            }
            result
        })
        .collect::<Vec<_>>();
    Ok(Some(
        json!({"command":command, "query":term, "count":rows.len(), "matches":rows}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_only_text_present_in_the_search_entry() {
        let rank = |term: &str| score(term, &[term], "Decay", "Measure reverberation time");
        assert!(rank("reverb") > 0);
        assert!(rank("time") > 0);
        assert_eq!(rank("rt60"), 0);
        assert_eq!(rank("t20"), 0);
        assert_eq!(rank("verb"), 0);
        assert_eq!(score("saturation", &["saturation"], "Harmonics", "THD"), 0);
    }

    #[test]
    fn lookup_finds_dsp_and_expression_from_actual_symbols() {
        for (query, expected) in [
            ("voice stealing", "midiKey("),
            ("pitch bend", "midiBend("),
            ("compressor", "compressorGain("),
            ("transport", "ppq:"),
            ("aftertouch", "midiPressure("),
            ("clap", "mud build"),
        ] {
            let report = run(&[query.to_owned()]).unwrap();
            let hits = report["matches"].as_array().unwrap();
            assert!(
                hits.iter()
                    .take(5)
                    .any(|hit| hit["path"].as_str().unwrap().starts_with(expected)),
                "{query}: {report}"
            );
        }
    }

    #[test]
    fn reference_examples_compile() {
        for &(source, doc) in REFERENCES {
            for (topic, text) in sections(doc) {
                for chunk in text.split("```mud\n").skip(1) {
                    let (code, _) = chunk.split_once("```").unwrap();
                    let code = if code.starts_with("fn linked(") {
                        format!(
                            "plugin Example \"Wtst\" {{ {code} spectral 512 {{ mask = linked(bin - 2); }} }}"
                        )
                    } else if code.starts_with("process {") {
                        format!(
                            "plugin Glow \"Glw1\" {{ param amount: Float = 1 in 0..1; {code} }}"
                        )
                    } else {
                        code.to_owned()
                    };
                    if code.contains("view \"View.mudx\";") {
                        let dir = tempfile::tempdir().unwrap();
                        let file = dir.path().join("Level.mud");
                        let markup = sections(include_str!("../skills/mud/views.md"))
                            .find(|(heading, _)| *heading == "Meter")
                            .unwrap()
                            .1
                            .split("```mudx\n")
                            .nth(1)
                            .unwrap()
                            .split("```")
                            .next()
                            .unwrap();
                        std::fs::write(&file, code).unwrap();
                        std::fs::write(dir.path().join("View.mudx"), markup).unwrap();
                        mud::compiler::compile(&file).unwrap();
                    } else {
                        mud::compiler::compile_str(&code)
                            .unwrap_or_else(|e| panic!("{source} {topic}: {e:?}"));
                    }
                }
            }
        }
    }
    #[test]
    fn skill_examples_use_current_syntax() {
        use clap::{Parser, error::ErrorKind};
        let skill = include_str!("../skills/mud/SKILL.md");
        for block in skill.split("```").skip(1).step_by(2) {
            let (lang, body) = block.split_once('\n').unwrap();
            match lang {
                "sh" => {
                    for cmd in body.lines().filter(|line| line.starts_with("mud ")) {
                        if let Err(e) = Cli::try_parse_from(cmd.split_ascii_whitespace()) {
                            assert_eq!(e.kind(), ErrorKind::DisplayHelp, "{cmd}\n{e}");
                        }
                    }
                }
                "json" => {
                    serde_json::from_str::<Value>(body).unwrap();
                }
                "mud" => {
                    mud::compiler::compile_str(&format!("plugin Example \"Sk01\" {{ {body} }}"))
                        .unwrap();
                }
                _ => {}
            }
        }
    }

    #[test]
    fn skill_references_and_sections_resolve() {
        let skill = include_str!("../skills/mud/SKILL.md");
        for file in skill
            .split('`')
            .skip(1)
            .step_by(2)
            .filter(|s| s.ends_with(".md"))
        {
            assert!(REFERENCES.iter().any(|&(name, _)| name == file), "{file}");
        }
        for &(file, doc) in REFERENCES {
            for (heading, body) in sections(doc) {
                assert_eq!(body.matches("```").count() % 2, 0, "{file} {heading}");
            }
        }
    }
}
