use crate::models::{LaunchTarget, LookupHistoryEntry, LookupSnapshot, LookupStatus};
use crate::tools::{convert_text_query, evaluate_expression, format_calc_result};
use crate::weather::url_encode;
use serde_json::Value;

pub const MAX_RECENT_LOOKUPS: usize = 4;

pub fn normalize_query(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_matches(|ch: char| ch.is_ascii_punctuation() && ch != '+' && ch != '#');
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(80).collect()
}

pub fn build_dictionary_url(query: &str) -> Option<String> {
    let clean = normalize_query(query);
    if clean.is_empty() || clean.contains(' ') {
        return None;
    }
    Some(format!(
        "https://api.dictionaryapi.dev/api/v2/entries/en/{}",
        url_encode(&clean)
    ))
}

pub fn build_wikipedia_url(query: &str) -> Option<String> {
    let clean = normalize_query(query);
    if clean.is_empty() {
        return None;
    }
    let slug = clean.replace(' ', "_");
    Some(format!(
        "https://en.wikipedia.org/api/rest_v1/page/summary/{}",
        url_encode(&slug)
    ))
}

pub fn parse_dictionary_json(raw: &str, query: &str) -> Option<LookupSnapshot> {
    let root: Value = serde_json::from_str(raw).ok()?;
    let entry = root.as_array()?.first()?;
    let title = entry.get("word")?.as_str()?.trim().to_string();

    let phonetic = entry
        .get("phonetic")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            entry
                .get("phonetics")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter()
                        .filter_map(|p| p.get("text").and_then(Value::as_str))
                        .find(|s| !s.trim().is_empty())
                })
        })
        .unwrap_or("");

    let meaning = entry.get("meanings")?.as_array()?.first()?;
    let pos = meaning
        .get("partOfSpeech")
        .and_then(Value::as_str)
        .unwrap_or("");
    let def_obj = meaning.get("definitions")?.as_array()?.first()?;
    let definition = def_obj.get("definition")?.as_str()?.trim().to_string();
    let example = def_obj
        .get("example")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let subtitle = match (phonetic.is_empty(), pos.is_empty()) {
        (false, false) => format!("{phonetic} · {pos}"),
        (false, true) => phonetic.to_string(),
        (true, false) => pos.to_string(),
        (true, true) => String::new(),
    };

    Some(LookupSnapshot {
        status: LookupStatus::Found,
        query: query.to_string(),
        title,
        subtitle,
        definition,
        example,
        source: "Dictionary".to_string(),
        recent: Vec::new(),
    })
}

pub fn parse_wikipedia_json(raw: &str, query: &str) -> Option<LookupSnapshot> {
    let val: Value = serde_json::from_str(raw).ok()?;
    if val.get("type").and_then(Value::as_str)
        == Some("https://mediawiki.org/wiki/HyperSwitch/errors/not_found")
    {
        return None;
    }
    let title = val.get("title")?.as_str()?.trim().to_string();
    let extract = val.get("extract")?.as_str()?.trim().to_string();
    if title.is_empty() || extract.is_empty() {
        return None;
    }
    let subtitle = val
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    Some(LookupSnapshot {
        status: LookupStatus::Found,
        query: query.to_string(),
        title,
        subtitle,
        definition: extract,
        example: String::new(),
        source: "Wikipedia".to_string(),
        recent: Vec::new(),
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LocalCommandOutcome {
    Snapshot(LookupSnapshot),
    SetWeatherCity(String),
    LaunchTarget { title: String, target: String },
}

/// Evaluates local Quick Lookup commands (`=math`, units, `@city`, `>app`) without network calls.
pub fn try_local_command(raw: &str, targets: &[LaunchTarget]) -> Option<LocalCommandOutcome> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(expr) = trimmed.strip_prefix('=') {
        let val = evaluate_expression(expr.trim());
        let snap = match val {
            Ok(v) => LookupSnapshot {
                status: LookupStatus::Found,
                query: trimmed.to_owned(),
                title: format_calc_result(v),
                subtitle: "Calculator".to_owned(),
                definition: format!("{} = {}", expr.trim(), format_calc_result(v)),
                example: String::new(),
                source: "Calc".to_owned(),
                recent: Vec::new(),
            },
            Err(e) => LookupSnapshot {
                status: LookupStatus::NotFound,
                query: trimmed.to_owned(),
                title: "Invalid expression".to_owned(),
                subtitle: "Calculator".to_owned(),
                definition: e,
                example: String::new(),
                source: "Calc".to_owned(),
                recent: Vec::new(),
            },
        };
        return Some(LocalCommandOutcome::Snapshot(snap));
    }
    if let Some(city_raw) = trimmed.strip_prefix('@') {
        let city = city_raw.trim();
        if !city.is_empty() {
            return Some(LocalCommandOutcome::SetWeatherCity(city.to_owned()));
        }
    }
    if let Some(app_query) = trimmed.strip_prefix('>') {
        let needle = app_query.trim().to_ascii_lowercase();
        let best = if needle.is_empty() {
            targets.first()
        } else {
            targets
                .iter()
                .find(|t| t.title.to_ascii_lowercase().starts_with(&needle))
                .or_else(|| {
                    targets
                        .iter()
                        .find(|t| t.title.to_ascii_lowercase().contains(&needle))
                })
        };
        if let Some(hit) = best {
            return Some(LocalCommandOutcome::LaunchTarget {
                title: hit.title.clone(),
                target: hit.target.clone(),
            });
        }
        return Some(LocalCommandOutcome::Snapshot(LookupSnapshot {
            status: LookupStatus::NotFound,
            query: trimmed.to_owned(),
            title: "No matching app".to_owned(),
            subtitle: "Launcher".to_owned(),
            definition: format!("Nothing matching '{}'", app_query.trim()),
            example: String::new(),
            source: "Launcher".to_owned(),
            recent: Vec::new(),
        }));
    }
    if let Some(conv) = convert_text_query(trimmed) {
        return Some(LocalCommandOutcome::Snapshot(LookupSnapshot {
            status: LookupStatus::Found,
            query: trimmed.to_owned(),
            title: conv.clone(),
            subtitle: "Unit Converter".to_owned(),
            definition: format!("{trimmed} -> {conv}"),
            example: String::new(),
            source: "Units".to_owned(),
            recent: Vec::new(),
        }));
    }
    None
}

pub fn push_recent_history(recent: &mut Vec<LookupHistoryEntry>, snap: &LookupSnapshot) {
    if snap.status != LookupStatus::Found {
        return;
    }
    recent.retain(|item| !item.query.eq_ignore_ascii_case(&snap.query));
    recent.insert(
        0,
        LookupHistoryEntry {
            query: snap.query.clone(),
            title: snap.title.clone(),
            subtitle: snap.subtitle.clone(),
            definition: snap.definition.clone(),
            source: snap.source.clone(),
        },
    );
    recent.truncate(MAX_RECENT_LOOKUPS);
}

/// Executes online Dictionary -> Wikipedia lookup through a platform HTTPS getter.
pub fn run_online_lookup_with(
    raw_query: &str,
    fetch: impl Fn(&str) -> Option<String>,
) -> LookupSnapshot {
    let query = normalize_query(raw_query);
    if query.is_empty() {
        return LookupSnapshot::default();
    }
    if let Some(dict_url) = build_dictionary_url(&query)
        && let Some(body) = fetch(&dict_url)
        && let Some(snap) = parse_dictionary_json(&body, &query)
    {
        return snap;
    }
    if let Some(wiki_url) = build_wikipedia_url(&query)
        && let Some(body) = fetch(&wiki_url)
        && let Some(snap) = parse_wikipedia_json(&body, &query)
    {
        return snap;
    }
    LookupSnapshot {
        status: LookupStatus::NotFound,
        query,
        title: "No definition found".to_owned(),
        subtitle: "Dictionary & Wikipedia".to_owned(),
        definition: "Try a single English word or a Wikipedia topic.".to_owned(),
        example: String::new(),
        source: "Offline".to_owned(),
        recent: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LocalCommandOutcome, normalize_query, parse_dictionary_json, parse_wikipedia_json,
        try_local_command,
    };
    use crate::models::{LaunchTarget, LookupStatus};

    #[test]
    fn quick_lookup_parses_dictionary_wikipedia_and_local_commands() {
        assert_eq!(normalize_query("  Hello!!  "), "Hello");
        let targets = vec![LaunchTarget {
            title: "Firefox".into(),
            subtitle: "Browser".into(),
            target: "/usr/bin/firefox".into(),
            kind_badge: "APP",
        }];
        match try_local_command("=200+10%", &targets).unwrap() {
            LocalCommandOutcome::Snapshot(s) => assert_eq!(s.title, "220"),
            _ => panic!("expected calculator snapshot"),
        }
        assert!(matches!(
            try_local_command("10 km to mi", &targets).unwrap(),
            LocalCommandOutcome::Snapshot(s) if s.title.contains("6.2137")
        ));
        assert!(matches!(
            try_local_command("@Tokyo", &targets).unwrap(),
            LocalCommandOutcome::SetWeatherCity(c) if c == "Tokyo"
        ));
        assert!(matches!(
            try_local_command(">fire", &targets).unwrap(),
            LocalCommandOutcome::LaunchTarget { title, .. } if title == "Firefox"
        ));

        let dict = r#"[{"word":"rust","phonetic":"/rʌst/","meanings":[{"partOfSpeech":"noun","definitions":[{"definition":"A reddish oxide coating."}]}]}]"#;
        let parsed = parse_dictionary_json(dict, "rust").unwrap();
        assert_eq!(parsed.status, LookupStatus::Found);
        assert_eq!(parsed.title, "rust");

        let wiki = r#"{"title":"Dynamic Island","description":"User interface element","extract":"A pill-shaped area around sensors."}"#;
        let wp = parse_wikipedia_json(wiki, "Dynamic Island").unwrap();
        assert_eq!(wp.source, "Wikipedia");
    }
}
