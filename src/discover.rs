//! Reports GitHub repositories that use or mention Blood but are neither listed nor ignored.
//!
//! Blood has no package manifest to search for yet, so discovery combines several signals: `.blood`
//! source files, mentions of the Blood repository or site, and repository topics. Each signal is
//! one entry in SIGNALS; add the manifest there once the compiler ships one.

use crate::github::{self, GitHub, Repository};
use crate::{read_json, token};
use anyhow::{Context, Result};
use serde::Deserialize;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

enum Search {
    /// Code search: each matching file is reported.
    Code(&'static str),
    /// Repository search: the repository itself matched.
    Repositories(&'static str),
}

struct Signal {
    /// How the report describes a match.
    label: &'static str,
    search: Search,
}

const SIGNALS: &[Signal] = &[
    // `.blood` is also used by Doom mods and other data files; requiring `fn` leaves Blood source.
    Signal { label: "Blood source", search: Search::Code("fn extension:blood") },
    Signal { label: "mentions `anomalyco/blood`", search: Search::Code("\"anomalyco/blood\"") },
    Signal { label: "mentions `blood-lang.org`", search: Search::Code("\"blood-lang.org\"") },
    Signal { label: "topic `blood-lang`", search: Search::Repositories("topic:blood-lang") },
    Signal { label: "topic `blood-language`", search: Search::Repositories("topic:blood-language") },
];

/// Repositories that are part of Blood itself, never candidates.
const UPSTREAM: &[&str] = &["anomalyco/blood"];
const PAGE_SIZE: usize = 100;
/// The search API returns at most 1,000 results per query.
const MAX_PAGES: usize = 10;
const MAX_RESULTS: u64 = (PAGE_SIZE * MAX_PAGES) as u64;
/// Code search allows 10 requests a minute.
const CODE_DELAY: Duration = Duration::from_secs(7);
/// Repository search allows 30.
const REPOSITORY_DELAY: Duration = Duration::from_secs(3);
/// Code search rejects longer queries.
const MAX_QUERY: usize = 256;
/// When a query has more results than the API pages through, the repositories on its first page
/// are excluded with `-repo:` and the query runs again, so one large repository can't hide the
/// rest. This bounds how often that happens.
const MAX_ROUNDS: usize = 10;
/// The workflow token is sometimes throttled even on its first request, so wait out rate limits
/// instead of failing the run.
const SEARCH_ATTEMPTS: u32 = 5;
const MAX_WAIT_SECONDS: f64 = 120.0;
/// Matched files listed per repository and signal before the rest are counted.
const FILES_SHOWN: usize = 3;

#[derive(Deserialize)]
struct SearchPage<T> {
    total_count: u64,
    items: Vec<T>,
}

#[derive(Deserialize)]
struct CodeHit {
    path: String,
    html_url: String,
    repository: HitRepository,
}

#[derive(Deserialize)]
struct HitRepository {
    full_name: String,
}

/// How a repository matched one signal.
#[derive(Default)]
struct Matches {
    /// Matching files as (path, URL); empty for repository searches.
    files: BTreeSet<(String, String)>,
}

/// Every candidate repository and what it matched, by signal label.
type Found = BTreeMap<String, BTreeMap<&'static str, Matches>>;

/// Spaces requests out to stay under the search rate limits.
struct Pacer {
    last: Cell<Option<Instant>>,
}

impl Pacer {
    fn wait(&self, delay: Duration) {
        if let Some(elapsed) = self.last.get().map(|last| last.elapsed()) {
            if elapsed < delay {
                sleep(delay - elapsed);
            }
        }
        self.last.set(Some(Instant::now()));
    }
}

/// How long GitHub asked us to wait after a 403 or 429, if it is a rate limit.
fn rate_limit_wait(error: &anyhow::Error, attempt: u32) -> Option<f64> {
    let Some(ureq::Error::Status(403 | 429, response)) = error.downcast_ref::<ureq::Error>() else { return None };
    let header = |name: &str| response.header(name).and_then(|v| v.parse::<f64>().ok());
    let reset = || -> Option<f64> {
        if response.header("X-RateLimit-Remaining") != Some("0") {
            return None;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
        Some((header("X-RateLimit-Reset")? - now + 1.0).max(1.0))
    };
    Some(header("Retry-After").or_else(reset).unwrap_or(15.0 * 2f64.powi(attempt as i32)).min(MAX_WAIT_SECONDS))
}

fn search_page<T: serde::de::DeserializeOwned>(github: &GitHub, pacer: &Pacer, kind: &str, query: &str, page: usize) -> Result<SearchPage<T>> {
    let delay = if kind == "code" { CODE_DELAY } else { REPOSITORY_DELAY };
    let url = GitHub::url(&["search", kind], &[("q", query), ("per_page", &PAGE_SIZE.to_string()), ("page", &page.to_string())]);
    let mut attempt = 0;
    loop {
        pacer.wait(delay);
        let error = match github.get(&url) {
            Ok(page) => return Ok(page),
            Err(error) => error,
        };
        match rate_limit_wait(&error, attempt) {
            Some(wait) if attempt + 1 < SEARCH_ATTEMPTS => {
                eprintln!("Rate limited on `{query}` page {page} ({error}); retrying in {wait:.0}s.");
                sleep(Duration::from_secs_f64(wait));
                attempt += 1;
            }
            _ => return Err(error),
        }
    }
}

/// Every page of one query, up to the API's limit.
fn all_pages<T: serde::de::DeserializeOwned>(github: &GitHub, pacer: &Pacer, kind: &str, query: &str, first: SearchPage<T>) -> Result<Vec<T>> {
    let mut items = first.items;
    let mut last = items.len() < PAGE_SIZE;
    for page in 2..=MAX_PAGES {
        if last {
            break;
        }
        let next = search_page::<T>(github, pacer, kind, query, page)?.items;
        last = next.len() < PAGE_SIZE;
        items.extend(next);
    }
    Ok(items)
}

fn excluding(query: &str, repositories: &BTreeSet<String>) -> String {
    std::iter::once(query.to_string()).chain(repositories.iter().map(|r| format!("-repo:{r}"))).collect::<Vec<_>>().join(" ")
}

fn search_code(github: &GitHub, pacer: &Pacer, query: &str) -> Result<Vec<CodeHit>> {
    let mut hits = vec![];
    let mut excluded = BTreeSet::new();
    for round in 1..=MAX_ROUNDS {
        let full = excluding(query, &excluded);
        let first = search_page::<CodeHit>(github, pacer, "code", &full, 1)?;
        let mut next = excluded.clone();
        next.extend(first.items.iter().map(|h| h.repository.full_name.clone()));
        let more = first.total_count > MAX_RESULTS;
        if !more || round == MAX_ROUNDS || excluding(query, &next).len() > MAX_QUERY {
            if more {
                eprintln!("warning: `{query}` has more than {MAX_RESULTS} results; some repositories may be missed.");
            }
            hits.extend(all_pages(github, pacer, "code", &full, first)?);
            break;
        }
        hits.extend(first.items);
        excluded = next;
    }
    Ok(hits)
}

fn search(github: &GitHub) -> Result<Found> {
    let pacer = Pacer { last: Cell::new(None) };
    let mut found = Found::new();
    for signal in SIGNALS {
        match signal.search {
            Search::Code(query) => {
                for hit in search_code(github, &pacer, query).with_context(|| format!("code search `{query}`"))? {
                    let matches = found.entry(hit.repository.full_name).or_default().entry(signal.label).or_default();
                    matches.files.insert((hit.path, hit.html_url));
                }
            }
            Search::Repositories(query) => {
                let first = search_page::<Repository>(github, &pacer, "repositories", query, 1).with_context(|| format!("repository search `{query}`"))?;
                for repo in all_pages(github, &pacer, "repositories", query, first)? {
                    found.entry(repo.full_name).or_default().entry(signal.label).or_default();
                }
            }
        }
    }
    Ok(found)
}

fn known_repositories() -> Result<HashSet<String>> {
    #[derive(Deserialize)]
    struct Ignored {
        repositories: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        repository: String,
    }
    #[derive(Deserialize)]
    struct Projects {
        projects: Vec<Project>,
    }
    #[derive(Deserialize)]
    struct Project {
        url: String,
    }

    let ignored = read_json::<Ignored>("ignored.json")?.repositories.into_iter().map(|e| e.repository);
    let listed = read_json::<Projects>("projects.json")?.projects.into_iter().filter_map(|p| github::target(&p.url)).map(|t| t.repository);
    Ok(UPSTREAM.iter().map(|r| r.to_string()).chain(ignored).chain(listed).map(|r| r.to_lowercase()).collect())
}

fn escape_cell(text: &str) -> String {
    text.replace('\\', "\\\\").replace('|', "\\|").replace('\n', " ")
}

fn describe(signals: &BTreeMap<&'static str, Matches>) -> String {
    let parts: Vec<String> = signals
        .iter()
        .map(|(label, matches)| {
            if matches.files.is_empty() {
                return label.to_string();
            }
            let mut files: Vec<String> = matches.files.iter().take(FILES_SHOWN).map(|(path, url)| format!("[`{}`]({url})", escape_cell(path))).collect();
            if matches.files.len() > FILES_SHOWN {
                files.push(format!("{} more", matches.files.len() - FILES_SHOWN));
            }
            format!("{label}: {}", files.join(", "))
        })
        .collect();
    parts.join("<br>")
}

fn render(found: &[(Repository, &BTreeMap<&'static str, Matches>)]) -> String {
    let mut report = String::from(
        "Repositories that use or mention Blood but are in neither `projects.json` nor `ignored.json`. Updated weekly by `.github/workflows/discover.yml`.\n\n\
         For each one, add it to `projects.json` or record why it is left out in `ignored.json`; either way it stops appearing here.\n\n\
         | Repository | Stars | Last push | Description | Matched |\n\
         | --- | ---: | --- | --- | --- |\n",
    );
    for (repo, signals) in found {
        let pushed = repo.pushed_at.as_deref().map_or("", |p| &p[..p.len().min(10)]);
        let description = escape_cell(repo.description.as_deref().unwrap_or(""));
        report += &format!("| [{}]({}) | {} | {pushed} | {description} | {} |\n", repo.full_name, repo.html_url, repo.stargazers_count, describe(signals));
    }
    report
}

pub fn run(output: Option<PathBuf>) -> Result<ExitCode> {
    let Some(token) = token() else {
        eprintln!("GITHUB_TOKEN is required: the code search API rejects anonymous requests.");
        return Ok(ExitCode::FAILURE);
    };
    let github = GitHub::new(Some(token));
    let known = known_repositories()?;
    let searched = search(&github)?;
    let mut found = vec![];
    for (name, signals) in &searched {
        if known.contains(&name.to_lowercase()) {
            continue;
        }
        let repo = match github.repository(name) {
            Ok(repo) => repo,
            Err(error) => {
                eprintln!("warning: skipping {name}: {error}");
                continue;
            }
        };
        // Renamed repositories resolve to their canonical name, which may be listed.
        if !known.contains(&repo.full_name.to_lowercase()) && !repo.fork && !repo.archived {
            found.push((repo, signals));
        }
    }
    found.sort_by_key(|(repo, _)| (std::cmp::Reverse(repo.stargazers_count), repo.full_name.to_lowercase()));

    let report = render(&found);
    match &output {
        Some(path) => std::fs::write(path, report).with_context(|| format!("writing {}", path.display()))?,
        None => print!("{report}"),
    }
    if let Ok(path) = std::env::var("GITHUB_OUTPUT") {
        let mut file = std::fs::OpenOptions::new().append(true).create(true).open(path).context("opening GITHUB_OUTPUT")?;
        writeln!(file, "count={}", found.len())?;
    }
    eprintln!("Found {} new candidate(s).", found.len());
    Ok(ExitCode::SUCCESS)
}
