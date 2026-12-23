//! Search the same declarations that drive the CLI, reference and measurements.
use crate::{Cli, catalog};
use anyhow::{Context, Result, ensure};
use clap::CommandFactory;
use serde_json::{Value, json};

const REFERENCE: &str = include_str!("../skills/mud/references/reference.md");
const LANGUAGE: &str = include_str!("../skills/mud/references/language.md");

pub const REFERENCES: &[(&str, &str)] = &[
    (
        "references/start.md",
        include_str!("../skills/mud/references/start.md"),
    ),
    ("references/language.md", LANGUAGE),
    (
        "references/spectral.md",
        include_str!("../skills/mud/references/spectral.md"),
    ),
    (
        "references/views.md",
        include_str!("../skills/mud/references/views.md"),
    ),
    (
        "references/audio.md",
        include_str!("../skills/mud/references/audio.md"),
    ),
    (
        "references/products.md",
        include_str!("../skills/mud/references/products.md"),
    ),
    (
        "references/html.md",
        include_str!("../skills/mud/references/html.md"),
    ),
    ("references/reference.md", REFERENCE),
];

pub fn guide() -> Value {
    json!({"file":"references/reference.md","text":REFERENCE.trim_end()})
}

pub fn language() -> Result<Value> {
    let (title, body) = sections(LANGUAGE)
        .find(|(title, _)| *title == "DSP in one page")
        .context("Missing language reference")?;
    Ok(json!({"file":"references/language.md", "text":format!("## {title}\n\n{body}")}))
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
    // Match an identifier as a unit before scoring its individual words.
    // Otherwise MUD_CACHE can rank the install page on the word "MUD".
    let identifier = query.contains('_')
        && body
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|word| word == query);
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
    } else if identifier {
        60 + weight
    } else if keys.len() > 1 && matched == keys.len() {
        weight + 15 + if body.contains(query) { 4 } else { 0 }
    } else if keys.len() > 1 && matched == 1 && weight == 2 {
        // Ignore a lone incidental mention in a multi-word query.
        0
    } else {
        weight
    }
}

pub fn run(args: &[String], docs: bool) -> Result<Value> {
    let query = args.join(" ").trim().to_ascii_lowercase();
    ensure!((2..=256).contains(&query.len()), "use mud search WORDS");
    let mut keys = words(&query).collect::<Vec<_>>();
    keys.sort_unstable();
    keys.dedup();
    ensure!(!keys.is_empty() || query == "|>", "use mud search WORDS");
    let rank = |label: &str, text: &str| score(&query, &keys, label, text);
    let mut hits = Vec::new();
    if !docs {
        let cli = Cli::command();
        // A complete command name takes precedence over a result field.
        if let Some((command, field)) = query.rsplit_once(' ')
            && catalog::lookup(&cli, &query).is_none()
            && catalog::lookup(&cli, command).is_some_and(|cmd| !cmd.is_hide_set())
            && let Some(result) = selectors(command, field)?
            && (result["count"] != 0 || field.contains(['.', '_']))
        {
            return Ok(result);
        }
        for (group, name, example) in catalog::entries(&cli) {
            let cmd = catalog::lookup(&cli, name).context("Missing command definition")?;
            let about = cmd.get_about().map(ToString::to_string).unwrap_or_default();
            let about_rank = rank(name, &about);
            let mut best = about_rank;
            let mut summary = about.clone();
            let mut terms = format!("{group} {about}");
            for arg in cmd
                .get_arguments()
                .filter(|a| !a.is_global_set() && !a.is_hide_set())
            {
                let Some(flag) = arg.get_long() else { continue };
                let help = arg.get_help().map(ToString::to_string).unwrap_or_default();
                terms.push_str(&format!(" {flag} {help}"));
                let score = rank(&format!("{name} {flag}"), &help);
                if score > best {
                    best = score;
                    summary = format!("--{flag}  {help}");
                }
            }
            best = best.max(rank(name, &terms));
            // Prefer a command whose short description covers the whole query
            // over a section with one heading word and incidental mentions.
            if keys.len() > 1 && about_rank >= 15 {
                best += 10;
            }
            if best > 0 {
                hits.push((
                    best,
                    json!({"path":format!("mud {name}"),"name":name,
                    "category":group,"summary":summary,"example":format!("mud {example}")}),
                ));
            }
        }
        for entry in mud::language::ENTRIES
            .values()
            .chain(mud::language::MEASUREMENTS.values())
        {
            let signature = entry.signature;
            let detail = entry.description;
            let score = rank(entry.name, &format!("{signature} {detail}"));
            if score > 0 {
                hits.push((
                    score + 1,
                    json!({"path":signature,"name":entry.name,
                    "category":"language","summary":detail,"example":entry.example}),
                ));
            }
        }
    }
    let mut best = None;
    for &(file, doc) in REFERENCES {
        for (heading, body) in sections(doc) {
            let score = rank(heading, &format!("{file} {body}"));
            if score == 0 {
                continue;
            }
            if docs && best.is_none_or(|(top, _, _, _)| score > top) {
                best = Some((score, file, heading, body));
            }
            // Keep the same fields on every row so column selection works
            // when a query matches both reference sections and commands.
            let summary = body
                .split("```")
                .step_by(2)
                .flat_map(str::lines)
                .find(|line| !line.is_empty() && !line.starts_with('|'))
                .and_then(|line| line.split_inclusive(". ").next())
                .unwrap_or(heading)
                .trim();
            hits.push((
                score,
                json!({"path":format!("{file}  {heading}"), "name":heading, "category":"docs",
                    "summary":summary, "example":format!("mud search --docs {heading:?}")}),
            ));
        }
    }
    hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let matches = hits.into_iter().map(|(_, row)| row).collect::<Vec<_>>();
    let mut report = json!({"query":query, "count":matches.len(), "matches":matches});
    if let Some((_, file, heading, body)) = best {
        report["file"] = json!(file);
        report["text"] = json!(format!("## {heading}\n\n{body}"));
    }
    Ok(report)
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
            let report = run(&[query.to_owned()], false).unwrap();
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
                if topic == "DSP modules" {
                    // Compile the files together. The CLI test also compares their output.
                    let dir = tempfile::tempdir().unwrap();
                    let mut files = text.split("```mud\n").skip(1);
                    for path in ["Sound.mud", "dsp/Level.mud"] {
                        let file = dir.path().join(path);
                        let code = files.next().unwrap().split_once("```").unwrap().0;
                        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                        std::fs::write(file, code).unwrap();
                    }
                    assert!(files.next().is_none());
                    mud::compiler::compile(&dir.path().join("Sound.mud")).unwrap();
                    continue;
                }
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
                        let views = REFERENCES
                            .iter()
                            .find_map(|&(name, text)| (name == "references/views.md").then_some(text))
                            .unwrap();
                        let markup = sections(views)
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
                    } else if crate::measure::source_is_plan(&code) {
                        crate::measure::check_source(std::path::Path::new(source), &code)
                            .unwrap_or_else(|e| panic!("{source} {topic}: {e:?}"));
                    } else {
                        mud::compiler::compile_str(&code)
                            .unwrap_or_else(|e| panic!("{source} {topic}: {e:?}"));
                    }
                }
            }
        }
    }
    #[test]
    fn on_demand_workflows_use_current_syntax() {
        use clap::{Parser, error::ErrorKind};
        let topics = [
            "Audio quality",
            "Comparing renders",
            "Spectrogram",
            "Signal flow",
            "Custom checks",
            "Make failures repeatable",
            "Run a controlled comparison",
            "Tone, dynamics and nonlinear processing",
            "Stereo and frequency",
            "Arrivals, echoes and room decay",
            "Crackles, pitch jumps and automation",
            "Play instruments and exercise external inputs",
            "Review the actual pixels",
            "Verify the deliverable",
        ];
        for topic in topics {
            let page = run(&[topic.to_owned()], true).unwrap();
            let section = page["text"].as_str().unwrap();
            assert!(section.starts_with(&format!("## {topic}\n")), "{topic}");
            for block in section.split("```").skip(1).step_by(2) {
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
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn skill_references_and_sections_resolve() {
        let skill = include_str!("../skills/mud/SKILL.md");
        let linked = skill
            .split("](")
            .skip(1)
            .map(|link| link.split(['#', ')']).next().unwrap())
            .filter(|s| s.ends_with(".md"))
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(linked, REFERENCES.iter().map(|&(name, _)| name).collect());
        for &(file, doc) in REFERENCES {
            assert!(file.starts_with("references/"), "{file}");
            for (heading, body) in sections(doc) {
                assert_eq!(body.matches("```").count() % 2, 0, "{file} {heading}");
            }
        }
    }
}
