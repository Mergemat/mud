//! The same reference ships with the executable, the skill and the CLI.
//! Each second-level heading is independently readable and fits one reply.
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};

const BOOK: &[(&str, &str)] = &[
    ("language.md", include_str!("../guide/language.md")),
    ("spectral.md", include_str!("../guide/spectral.md")),
    ("views.md", include_str!("../guide/views.md")),
    ("audio.md", include_str!("../guide/audio.md")),
    ("products.md", include_str!("../guide/products.md")),
];

fn sections(page: &str) -> impl Iterator<Item = (&str, &str)> {
    page.split("\n## ").skip(1).filter_map(|chunk| {
        let (heading, body) = chunk.split_once('\n')?;
        Some((heading.trim(), body.trim()))
    })
}

fn words(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
}

// Prefer a complete heading, then its words, then a term in the body.
// API names are case-insensitive, including names without the Wave prefix.
fn score(title: &str, body: &str, key: &str) -> u8 {
    if title.eq_ignore_ascii_case(key) || title.replace(' ', "-").eq_ignore_ascii_case(key) {
        return 4;
    }
    let matches = |word: &str| {
        word.eq_ignore_ascii_case(key)
            || word
                .strip_suffix('s')
                .is_some_and(|s| s.eq_ignore_ascii_case(key))
    };
    if title.split_whitespace().any(matches) || words(title).any(matches) {
        return 3;
    }
    if words(body).any(matches) {
        return 2;
    }
    u8::from(body.to_ascii_lowercase().contains(key))
}

pub(crate) fn lookup(term: &str) -> Result<Value> {
    let key = term.trim().to_ascii_lowercase();
    ensure!(
        (2..=96).contains(&key.len()),
        "use wave guide topics to find a term"
    );
    if key == "topics" {
        let index = BOOK
            .iter()
            .map(|(name, doc)| {
                format!(
                    "{}  {}",
                    name.trim_end_matches(".md"),
                    sections(doc)
                        .map(|(title, _)| title)
                        .collect::<Vec<_>>()
                        .join(" · ")
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        return Ok(json!({"text":index}));
    }
    let mut best = None;
    let mut priority = 0;
    for (source, doc) in BOOK {
        for (topic, text) in sections(doc) {
            let rank = score(topic, text, &key);
            if rank > priority {
                priority = rank;
                best = Some((source, topic, text));
                if rank == 4 {
                    break;
                }
            }
        }
        if priority == 4 {
            break;
        }
    }
    let Some((source, topic, text)) = best else {
        bail!("unknown guide term. Try wave guide topics or wave describe COMMAND")
    };
    Ok(json!({"source":source,"topic":topic,"text":text}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_reference_is_unique_balanced_and_fits_the_wire_budget() {
        let mut titles = std::collections::HashSet::new();
        for (page, doc) in BOOK {
            for (topic, text) in sections(doc) {
                assert!(titles.insert(topic), "{topic}");
                assert_eq!(text.matches("\x60\x60\x60").count() % 2, 0, "{topic}");
                let mut data = lookup(topic).unwrap();
                assert_eq!(data["source"], *page);
                assert_eq!(data["text"], text);
                data["ok"] = json!(true);
                assert!(serde_json::to_vec(&data).unwrap().len() < 1024, "{topic}");
            }
        }
        assert!(lookup("topics").unwrap().to_string().len() < 1000);
    }
}
