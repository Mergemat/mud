//! Language-only discovery. Never mix analysis flags with processor limits.
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use mud::language::{self, ENTRIES};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Command {
    /// Find DSP and measurement symbols by name, description or example
    Search {
        #[arg(required = true)]
        words: Vec<String>,
        #[arg(long,value_parser=["plugin","process","spectral","fn","spectral-fn","measure"])]
        context: Option<String>,
    },
    /// Look up exact names together, e.g. mud lang describe input other channel
    Describe {
        #[arg(required = true, value_name = "NAME")]
        names: Vec<String>,
        #[arg(long,value_parser=["plugin","process","spectral","fn","spectral-fn","measure"])]
        context: Option<String>,
    },
    /// List DSP and measurement symbols, optionally limited to a particular scope
    List {
        #[arg(long,value_parser=["plugin","process","spectral","fn","spectral-fn","measure"])]
        context: Option<String>,
    },
    /// Ask the editor for completions at a cursor, even in incomplete code
    Complete {
        file: PathBuf,
        /// One-based line and character, e.g. 5:18
        #[arg(long)]
        at: String,
        /// Plugin entry when FILE is an included fragment
        #[arg(long)]
        entry: Option<PathBuf>,
        /// Show only names beginning with this text
        #[arg(long)]
        prefix: Option<String>,
    },
}

fn describe(entry: &language::Entry) -> Value {
    let mut v = json!(entry);
    v["execution"] = json!(entry.execution());
    v
}

// Prefer DSP for names shared with offline programs unless a scope was requested.
fn entries(context: Option<&str>) -> impl Iterator<Item = &'static language::Entry> + '_ {
    ENTRIES
        .values()
        .chain(
            language::MEASUREMENTS
                .values()
                .filter(move |e| context.is_some() || language::lookup(e.name).is_none()),
        )
        .filter(move |e| context.is_none_or(|k| e.available(k)))
}

fn suggestion(name: &str, context: Option<&str>) -> Option<&'static str> {
    language::suggestion(name, entries(context).map(|e| e.name))
}

fn scope_arg(context: Option<&str>) -> String {
    context.map_or_else(String::new, |k| format!(" --context {k}"))
}

pub fn run(action: &Command, full: bool) -> Result<Value> {
    let (query, context) = match action {
        Command::Describe { names, context } => {
            let scope = context.as_deref();
            let lookup = |name: &String| {
                entries(scope).find(|e| e.name == name).map(describe).with_context(|| {
                let suffix = scope_arg(scope);
                if let Some(k) = suggestion(name, scope) {
                    format!("Unknown symbol '{name}'. Did you mean '{k}'? Run mud lang describe {k}{suffix}.")
                } else {
                    format!("Unknown symbol '{name}'. Use mud lang list{suffix}.")
                }
            })
            };
            if let [name] = names.as_slice() {
                return lookup(name);
            }
            let items = names.iter().map(lookup).collect::<Result<Vec<_>>>()?;
            return Ok(json!({"context":context, "count":items.len(), "items":items}));
        }
        Command::Complete {
            file,
            entry,
            at,
            prefix,
        } => {
            let mut v = crate::lsp::completions(file, at, entry.as_deref())?;
            let items = v["items"].as_array_mut().unwrap();
            if let Some(prefix) = prefix {
                let prefix = prefix.to_lowercase();
                items.retain(|i| {
                    i["label"]
                        .as_str()
                        .is_some_and(|s| s.to_lowercase().starts_with(&prefix))
                });
            }
            if !full {
                for item in items.iter_mut() {
                    item.as_object_mut()
                        .unwrap()
                        .retain(|k, _| matches!(k.as_str(), "label" | "detail"));
                }
            }
            v["count"] = json!(items.len());
            return Ok(v);
        }
        Command::Search { words, context } => {
            let query = words.join(" ").trim().to_ascii_lowercase();
            ensure!(
                (1..=256).contains(&query.len())
                    && (query == "|>" || query.bytes().any(|c| c.is_ascii_alphanumeric())),
                "Provide a language symbol or search term"
            );
            (query, context)
        }
        Command::List { context } => (String::new(), context),
    };
    let keys = query
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|k| !k.is_empty())
        .collect::<Vec<_>>();
    let mut hits = vec![];
    for entry in entries(context.as_deref()) {
        let score = if query.is_empty() {
            1
        } else {
            let text = format!(
                "{} {} {}",
                entry.signature, entry.description, entry.example
            );
            crate::find::score(&query, &keys, entry.name, &text)
        };
        if score > 0 {
            let mut item = if full {
                describe(entry)
            } else {
                json!({"name":entry.name,"signature":entry.signature,"contexts":entry.contexts})
            };
            if !query.is_empty() {
                item["description"] = json!(entry.description);
            }
            hits.push((score, item));
        }
    }
    hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    if !query.is_empty()
        && let Some((_, top)) = hits.first_mut()
    {
        let table = if top["contexts"][0] == "measure" {
            &language::MEASUREMENTS
        } else {
            &ENTRIES
        };
        let entry = &table[top["name"].as_str().unwrap()];
        *top = describe(entry);
    }
    let count = hits.len();
    if !query.is_empty() && !full {
        hits.truncate(6);
    }
    let items = hits.into_iter().map(|(_, row)| row).collect::<Vec<_>>();
    let mut v = json!({"query":query,"context":context,"count":count,"items":items});
    if count > items.len() {
        v["hint"] = json!(format!(
            "{} more results. Use --full or narrow with --context.",
            count - items.len()
        ));
    }
    if items.is_empty()
        && let Some(s) = suggestion(&query, context.as_deref())
    {
        v["suggestion"] = json!(s);
    }
    Ok(v)
}

pub fn text(v: &Value) -> String {
    if let Some(text) = v["text"].as_str() {
        return text.into();
    }
    if v.get("signature").is_some() {
        let get = |k: &str| v[k].as_str().unwrap_or_default();
        let contexts = v["contexts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        return format!(
            "{}\n{}\nAvailable in  {contexts}\nExecution     {}\nExample       {}",
            get("signature"),
            get("description"),
            get("execution"),
            get("example")
        );
    }
    let items = v["items"].as_array().unwrap();
    if items.is_empty() {
        let suffix = scope_arg(v["context"].as_str());
        return v["suggestion"].as_str().map_or_else(
            || format!("No matches in this context. Try mud lang list{suffix}."),
            |s| format!("Did you mean {s}? Run mud lang describe {s}{suffix}."),
        );
    }
    let mut lines = items
        .iter()
        .enumerate()
        .map(|(index, row)| {
            if index == 0
                && row.get("execution").is_some()
                && v["query"].as_str().is_some_and(|s| !s.is_empty())
            {
                return text(row);
            }
            let label = row["signature"]
                .as_str()
                .or_else(|| row["label"].as_str())
                .unwrap_or_default();
            let detail = row["description"]
                .as_str()
                .or_else(|| row["detail"].as_str())
                .unwrap_or_default();
            let mut text = if detail.is_empty() || detail == label {
                label.to_owned()
            } else {
                format!("{label}  {detail}")
            };
            if let Some(example) = row["example"].as_str() {
                text += &format!("\n    {example}");
            }
            if let Some(insert) = row["insertText"].as_str() {
                text += &format!("\n    {insert}");
            }
            text
        })
        .collect::<Vec<_>>();
    if let Some(hint) = v["hint"].as_str() {
        lines.push(hint.into());
    }
    lines.join("\n")
}
