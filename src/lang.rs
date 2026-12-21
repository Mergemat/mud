//! Language-only discovery. Never mix analysis flags with processor limits.
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use mud::language::{self, ENTRIES};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Command {
    /// Find DSP symbols by name, description or example
    Search {
        #[arg(required = true)]
        words: Vec<String>,
        #[arg(long,value_parser=["plugin","process","spectral","fn","spectral-fn"])]
        context: Option<String>,
    },
    /// Show signature, units, valid contexts, execution and a usage example
    Describe { name: String },
    /// List DSP symbols, optionally limited to a particular scope
    List {
        #[arg(long,value_parser=["plugin","process","spectral","fn","spectral-fn"])]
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

pub fn describe(entry: &language::Entry) -> Value {
    let mut v = json!(entry);
    v["execution"] = json!(entry.execution());
    v
}

pub fn run(action: &Command, full: bool) -> Result<Value> {
    let (query, context) = match action {
        Command::Describe { name } => {
            let entry=language::lookup(name).with_context(||{
                if let Some(k)=language::suggestion(name,ENTRIES.keys().copied()){
                    format!("Unknown DSP symbol '{name}'. Did you mean '{k}'? Run mud lang describe {k}.")
                }else{format!("Unknown DSP symbol '{name}'. Use mud lang search WORDS or mud symbols FILE.")}
            })?;
            return Ok(describe(entry));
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
                    && query.bytes().any(|c| c.is_ascii_alphanumeric()),
                "Provide a DSP symbol or search term"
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
    for entry in ENTRIES
        .values()
        .filter(|e| context.as_deref().is_none_or(|key| e.available(key)))
    {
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
        let entry = language::lookup(top["name"].as_str().unwrap()).unwrap();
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
        && let Some(s) = language::suggestion(
            &query,
            ENTRIES
                .values()
                .filter(|e| context.as_deref().is_none_or(|k| e.available(k)))
                .map(|e| e.name),
        )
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
        return v["suggestion"].as_str().map_or_else(
            || "No matches in this context. Try mud lang list.".into(),
            |s| format!("Did you mean {s}? Run mud lang describe {s}."),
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
