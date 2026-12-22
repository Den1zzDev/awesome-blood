//! Reports GitHub repositories that use or mention Blood but are neither listed nor ignored.
//!
//! Every Blood package has a `package.blood` manifest, which is the strongest signal. Repository
//! topics and descriptions, loose `.blood` source and mentions of Blood catch the rest. Each signal
//! is one entry in SIGNALS, strongest first. GitHub throttles code search heavily, so a signal that
//! fails is reported and skipped instead of discarding what the others found.

use crate::github::{self, GitHub, Repository};
use crate::{read_json, token};
use anyhow::{ensure, Context, Result};
use rayon::prelude::*;
use serde::Deserialize;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

enum Search {
    /// Code search, up to a number of result pages: each matching file is reported.
    Code(&'static str, usize),
    /// Repository search: the repository itself matched.
    Repositories(&'static str),
}

struct Signal {
    /// How the report describes a match.
    label: &'static str,
    /// Whether a match means the repository uses Blood, rather than only mentioning it.
    uses_blood: bool,
    search: Search,
}

const SIGNALS: &[Signal] = &[
    Signal { label: "Blood package", uses_blood: true, search: Search::Code("filename:package.blood -repo:anomalyco/blood", MAX_PAGES) },
    Signal { label: "topic `blood-lang`", uses_blood: true, search: Search::Repositories("topic:blood-lang") },
    Signal { label: "topic `bloodlang`", uses_blood: true, search: Search::Repositories("topic:bloodlang") },
    Signal { label: "topic `blood-language`", uses_blood: true, search: Search::Repositories("topic:blood-language") },
    // Blood was announced on 2026-12-12; the date leaves out older uses of the phrase.
    Signal {
        label: "described as written in Blood",
        uses_blood: true,
        search: Search::Repositories("\"written in blood\" in:description created:>=2026-12-12"),
    },
    // The broad searches leave out Anomaly's own repositories, whose thousands of matches would
    // use up the rate limit; the manifest search still finds those.
    // `.blood` is also used by Doom mods and other data files; requiring `fn` leaves Blood source.
    Signal { label: "Blood source", uses_blood: true, search: Search::Code("fn extension:blood -user:anomalyco -repo:jkindrix/blood", 3) },
    Signal { label: "mentions `anomalyco/blood`", uses_blood: false, search: Search::Code("\"anomalyco/blood\" -user:anomalyco", 3) },
    Signal { label: "mentions `blood-lang.org`", uses_blood: false, search: Search::Code("\"blood-lang.org\" -user:anomalyco", 3) },
];

/// Repositories that are part of Blood itself, never candidates.
const UPSTREAM: &[&str] = &["anomalyco/blood"];
const PAGE_SIZE: usize = 100;
/// The search API returns at most 1,000 results per query.
const MAX_PAGES: usize = 10;
/// Code search allows 10 requests a minute.
const CODE_DELAY: Duration = Duration::from_secs(7);
/// Repository search allows 30.
const REPOSITORY_DELAY: Duration = Duration::from_secs(3);
/// The workflow token is sometimes throttled even on its first request, so wait out rate limits
/// instead of failing the run.
const SEARCH_ATTEMPTS: u32 = 5;
const MAX_WAIT_SECONDS: f64 = 120.0;
/// Matched files listed per repository and signal before the rest are counted.
const FILES_SHOWN: usize = 2;
/// Repositories listed per section; GitHub rejects issue bodies over 65,536 characters.
const USING_SHOWN: usize = 60;
const MENTIONING_SHOWN: usize = 25;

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
    // GitHub often asks for a second or two while the limit still holds, so back off regardless.
    let backoff = 10.0 * 2f64.powi(attempt as i32);
    Some(header("Retry-After").or_else(reset).unwrap_or(backoff).max(backoff).min(MAX_WAIT_SECONDS))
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

/// The first `pages` pages of one query.
fn search_all<T: serde::de::DeserializeOwned>(github: &GitHub, pacer: &Pacer, kind: &str, query: &str, pages: usize) -> Result<Vec<T>> {
    let mut items = vec![];
    for page in 1..=pages {
        let next = search_page::<T>(github, pacer, kind, query, page)?;
        let last = next.items.len() < PAGE_SIZE;
        items.extend(next.items);
        if last {
            break;
        }
        if page == pages && next.total_count > (pages * PAGE_SIZE) as u64 {
            eprintln!("warning: read {} of {} results for `{query}`; some repositories may be missed.", pages * PAGE_SIZE, next.total_count);
        }
    }
    Ok(items)
}

fn search_signal(github: &GitHub, pacer: &Pacer, signal: &Signal, found: &mut Found) -> Result<()> {
    match signal.search {
        Search::Code(query, pages) => {
            for hit in search_all::<CodeHit>(github, pacer, "code", query, pages)? {
                // `filename:` also matches longer names, such as `ass.package.blood.json`.
                if query.starts_with("filename:package.blood") && hit.path.rsplit('/').next() != Some("package.blood") {
                    continue;
                }
                let matches = found.entry(hit.repository.full_name).or_default().entry(signal.label).or_default();
                matches.files.insert((hit.path, hit.html_url));
            }
        }
        Search::Repositories(query) => {
            for repo in search_all::<Repository>(github, pacer, "repositories", query, MAX_PAGES)? {
                found.entry(repo.full_name).or_default().entry(signal.label).or_default();
            }
        }
    }
    Ok(())
}

/// Everything the signals found, and the labels of those that failed.
fn search(github: &GitHub) -> (Found, Vec<&'static str>) {
    let pacer = Pacer { last: Cell::new(None) };
    let mut found = Found::new();
    let mut retry = vec![];
    for signal in SIGNALS {
        if let Err(error) = search_signal(github, &pacer, signal, &mut found) {
            eprintln!("Search failed for {}: {error:#}; trying again after the others.", signal.label);
            retry.push(signal);
        }
    }
    // A rate limit that outlasts one signal's attempts has often lifted by the time the rest finish.
    let mut failed = vec![];
    for signal in retry {
        if let Err(error) = search_signal(github, &pacer, signal, &mut found) {
            // Shown as an annotation on the workflow run.
            eprintln!("::warning::Search failed for {}: {error:#}", signal.label);
            failed.push(signal.label);
        }
    }
    (found, failed)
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

type Candidate<'a> = (Repository, &'a BTreeMap<&'static str, Matches>);

fn table(report: &mut String, candidates: &[&Candidate], shown: usize) {
    *report += "| Repository | Stars | Last push | Description | Matched |\n| --- | ---: | --- | --- | --- |\n";
    for (repo, signals) in candidates.iter().take(shown) {
        let pushed = repo.pushed_at.as_deref().map_or("", |p| &p[..p.len().min(10)]);
        let description = escape_cell(repo.description.as_deref().unwrap_or(""));
        *report += &format!("| [{}]({}) | {} | {pushed} | {description} | {} |\n", repo.full_name, repo.html_url, repo.stargazers_count, describe(signals));
    }
    if candidates.len() > shown {
        *report += &format!("\n{} more not shown.\n", candidates.len() - shown);
    }
}

fn uses_blood(signals: &BTreeMap<&'static str, Matches>) -> bool {
    SIGNALS.iter().any(|s| s.uses_blood && signals.contains_key(s.label))
}

fn render(found: &[Candidate], failed: &[&str]) -> String {
    let mut report = String::from(
        "Repositories that use or mention Blood but are in neither `projects.json` nor `ignored.json`. Updated daily by `.github/workflows/discover.yml`.\n\n\
         For each one, add it to `projects.json` or record why it is left out in `ignored.json`; either way it stops appearing here.\n",
    );
    if !failed.is_empty() {
        report += &format!("\n> [!WARNING]\n> This report is incomplete. These searches failed: {}.\n", failed.join(", "));
    }
    let (using, mentioning): (Vec<&Candidate>, Vec<&Candidate>) = found.iter().partition(|(_, signals)| uses_blood(signals));
    if !using.is_empty() {
        report += &format!("\n## Uses Blood ({})\n\n", using.len());
        table(&mut report, &using, USING_SHOWN);
    }
    if !mentioning.is_empty() {
        report += &format!("\n<details>\n<summary>Only mentions Blood ({})</summary>\n\n", mentioning.len());
        table(&mut report, &mentioning, MENTIONING_SHOWN);
        report += "\n</details>\n";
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
    let (searched, failed) = search(&github);
    // An empty report closes the discovery issue, so never write one from failed searches.
    ensure!(failed.is_empty() || !searched.is_empty(), "no search returned results");
    let unknown: Vec<_> = searched.iter().filter(|(name, _)| !known.contains(&name.to_lowercase())).collect();
    let fetched: Vec<_> = unknown.into_par_iter().map(|(name, signals)| (name, signals, github.repository(name))).collect();
    let mut found = vec![];
    for (name, signals, result) in fetched {
        let repo = match result {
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

    ensure!(failed.is_empty() || !found.is_empty(), "some searches failed and the rest found nothing new");
    let report = render(&found, &failed);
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
