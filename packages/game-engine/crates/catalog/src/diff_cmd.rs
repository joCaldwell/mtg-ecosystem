//! Compare two saved coverage outputs (`records.tsv` or coverage directories):
//! counts, newly compiling cards, newly refused cards, and top refusal reasons.
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

pub(crate) const DEFAULT_LIMIT: usize = 10;
const OK_STATUS: &str = "lowered_validated";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CoverageRow {
    pub oracle_id: String,
    pub name: String,
    pub status: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CoverageIndex {
    pub rows: BTreeMap<String, CoverageRow>,
    pub blockers: BTreeMap<String, Vec<String>>,
    pub legal: BTreeSet<String>,
}

pub(crate) fn unescape_tsv(s: &str) -> String {
    if !s.contains('\\') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) fn load_coverage(path: &Path) -> Result<CoverageIndex, String> {
    let (records_path, blockers_path) = if path.is_dir() {
        (path.join("records.tsv"), Some(path.join("blockers.tsv")))
    } else {
        (path.to_path_buf(), None)
    };
    let text = fs::read_to_string(&records_path)
        .map_err(|e| format!("{}: {e}", records_path.display()))?;
    let mut index = CoverageIndex::default();
    let mut lines = text.lines();
    let header = lines
        .next()
        .ok_or_else(|| format!("{}: empty file", records_path.display()))?;
    if !header.starts_with("oracle_id\tname\tstatus\treason") {
        return Err(format!(
            "{}: expected records.tsv header, found {header:?}",
            records_path.display()
        ));
    }
    for (i, line) in lines.enumerate() {
        if line.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 4 {
            return Err(format!(
                "{}:{}: expected 4 columns",
                records_path.display(),
                i + 2
            ));
        }
        let oracle_id = unescape_tsv(cols[0]);
        let row = CoverageRow {
            oracle_id: oracle_id.clone(),
            name: unescape_tsv(cols[1]),
            status: unescape_tsv(cols[2]),
            reason: unescape_tsv(cols[3]),
        };
        index.rows.insert(oracle_id, row);
    }
    if let Some(blockers_path) = blockers_path.filter(|p| p.is_file()) {
        let btext = fs::read_to_string(&blockers_path)
            .map_err(|e| format!("{}: {e}", blockers_path.display()))?;
        for line in btext.lines().skip(1) {
            if line.is_empty() {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() < 6 {
                continue;
            }
            let id = unescape_tsv(cols[0]);
            if cols[1] == "true" {
                index.legal.insert(id.clone());
            }
            let code = unescape_tsv(cols[5]);
            let entry = index.blockers.entry(id).or_default();
            if !entry.contains(&code) {
                entry.push(code);
            }
        }
    }
    Ok(index)
}

#[derive(Debug, PartialEq, Eq)]
struct DiffArgs {
    old: PathBuf,
    new: PathBuf,
    limit: usize,
    show_reasons: bool,
}

fn parse_diff_args(args: &[String]) -> Result<DiffArgs, String> {
    let mut positional = Vec::new();
    let mut limit = DEFAULT_LIMIT;
    let mut show_reasons = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--all" => limit = usize::MAX,
            "--reasons" => show_reasons = true,
            "--limit" => {
                i += 1;
                let raw = args.get(i).ok_or("--limit requires a positive integer")?;
                limit = raw
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| format!("invalid --limit {raw:?}"))?;
            }
            flag if flag.starts_with("--") => return Err(format!("unknown diff flag {flag:?}")),
            value => positional.push(PathBuf::from(value)),
        }
        i += 1;
    }
    let [old, new] = positional.as_slice() else {
        return Err(
            "usage: mtg-catalog diff OLD_COV NEW_COV [--limit N | --all] [--reasons]".into(),
        );
    };
    Ok(DiffArgs {
        old: old.clone(),
        new: new.clone(),
        limit,
        show_reasons,
    })
}

fn format_grouped(
    out: &mut String,
    items: &[(&str, &str, &str)],
    prefix: &str,
    verb: &str,
    limit: usize,
) {
    let mut by_reason: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for &(name, status, reason) in items {
        let key = if reason.is_empty() {
            status.to_owned()
        } else {
            format!("{status}: {reason}")
        };
        by_reason.entry(key).or_default().push(name);
    }
    let mut reasons: Vec<(String, Vec<&str>)> = by_reason.into_iter().collect();
    reasons.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    for (reason, names) in reasons.iter().take(limit) {
        let sample: Vec<&str> = names.iter().copied().take(3).collect();
        let more = names.len().saturating_sub(sample.len());
        let suffix = if more > 0 {
            format!(", +{more}")
        } else {
            String::new()
        };
        let _ = writeln!(
            out,
            "  {:>4}  {reason} ({}{suffix})",
            names.len(),
            sample.join(", ")
        );
    }
    if reasons.len() > limit {
        let _ = writeln!(
            out,
            "  ... ({} more reasons; pass --limit N or --all)",
            reasons.len() - limit
        );
    }
    for &(name, status, reason) in items.iter().take(limit) {
        let detail = if reason.is_empty() {
            status.to_owned()
        } else {
            format!("{status}: {reason}")
        };
        let _ = writeln!(out, "  {prefix} {name} | {verb}{detail}");
    }
    if items.len() > limit {
        let _ = writeln!(
            out,
            "  ... ({} more cards; pass --limit N or --all)",
            items.len() - limit
        );
    }
}

pub(crate) fn render_diff(
    old: &CoverageIndex,
    new: &CoverageIndex,
    limit: usize,
    show_reasons: bool,
) -> String {
    let mut shared = 0usize;
    let mut old_ok = 0usize;
    let mut new_ok = 0usize;
    let mut gained: Vec<(&str, &str, &str)> = Vec::new();
    let mut lost: Vec<(&str, &str, &str)> = Vec::new();
    let mut reason_changed = 0usize;

    for (id, new_row) in &new.rows {
        let Some(old_row) = old.rows.get(id) else {
            continue;
        };
        shared += 1;
        let was_ok = old_row.status == OK_STATUS;
        let is_ok = new_row.status == OK_STATUS;
        if was_ok {
            old_ok += 1;
        }
        if is_ok {
            new_ok += 1;
        }
        match (was_ok, is_ok) {
            (false, true) => gained.push((&new_row.name, &old_row.status, &old_row.reason)),
            (true, false) => lost.push((&new_row.name, &new_row.status, &new_row.reason)),
            (false, false)
                if (old_row.status.as_str(), old_row.reason.as_str())
                    != (new_row.status.as_str(), new_row.reason.as_str()) =>
            {
                reason_changed += 1;
            }
            _ => {}
        }
    }
    gained.sort_by(|a, b| a.0.cmp(b.0));
    lost.sort_by(|a, b| a.0.cmp(b.0));

    let only_old = old.rows.len().saturating_sub(shared);
    let only_new = new.rows.len().saturating_sub(shared);
    let delta = new_ok as isize - old_ok as isize;
    let mut out = String::new();
    let _ = write!(
        out,
        "compared: {shared} (old: {old_ok} ok, new: {new_ok} ok, delta: {delta:+}, gained: {}, lost: {}, reason_changed: {reason_changed}",
        gained.len(),
        lost.len()
    );
    if only_old > 0 {
        let _ = write!(out, ", only_in_old: {only_old}");
    }
    if only_new > 0 {
        let _ = write!(out, ", only_in_new: {only_new}");
    }
    out.push_str(")\n");

    if !lost.is_empty() {
        let _ = writeln!(out, "lost ({}):", lost.len());
        format_grouped(&mut out, &lost, "-", "", limit);
    }
    if !gained.is_empty() {
        let _ = writeln!(out, "gained ({}):", gained.len());
        format_grouped(&mut out, &gained, "+", "was ", limit);
    }
    if show_reasons {
        let mut remaining: BTreeMap<(String, String), Vec<&str>> = BTreeMap::new();
        for row in new.rows.values() {
            if row.status != OK_STATUS {
                remaining
                    .entry((row.status.clone(), row.reason.clone()))
                    .or_default()
                    .push(&row.name);
            }
        }
        let mut sorted: Vec<_> = remaining.into_iter().collect();
        sorted.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
        let total_refused: usize = sorted.iter().map(|(_, v)| v.len()).sum();
        let _ = writeln!(
            out,
            "remaining refusals ({total_refused} cards, {} distinct reasons):",
            sorted.len()
        );
        for ((status, reason), mut names) in sorted.into_iter().take(limit) {
            names.sort();
            let sample: Vec<&str> = names.iter().copied().take(3).collect();
            let _ = writeln!(
                out,
                "  {:>4}  {status}: {reason} ({})",
                names.len(),
                sample.join(", ")
            );
        }
    }
    out
}

pub(crate) fn cmd_diff(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let cli = parse_diff_args(args)?;
    let old = load_coverage(&cli.old)?;
    let new = load_coverage(&cli.new)?;
    print!("{}", render_diff(&old, &new, cli.limit, cli.show_reasons));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, name: &str, status: &str, reason: &str) -> (String, CoverageRow) {
        (
            id.into(),
            CoverageRow {
                oracle_id: id.into(),
                name: name.into(),
                status: status.into(),
                reason: reason.into(),
            },
        )
    }

    #[test]
    fn diff_reports_gained_lost_and_bounds_default_output() {
        let mut old = CoverageIndex::default();
        let mut new = CoverageIndex::default();
        for i in 0..12 {
            let id = format!("g{i:02}");
            let name = format!("Gained {i:02}");
            old.rows
                .extend([row(&id, &name, "unsupported", "verb:old")]);
            new.rows.extend([row(&id, &name, OK_STATUS, "")]);
        }
        old.rows.extend([
            row("l0", "Lost Card", OK_STATUS, ""),
            row("s0", "Still Refused", "unsupported", "verb:a"),
            row("o0", "Only Old", OK_STATUS, ""),
        ]);
        new.rows.extend([
            row("l0", "Lost Card", "unsupported", "verb:regressed"),
            row("s0", "Still Refused", "unsupported", "verb:b"),
        ]);

        let bounded = render_diff(&old, &new, DEFAULT_LIMIT, false);
        assert!(bounded.starts_with(
            "compared: 14 (old: 1 ok, new: 12 ok, delta: +11, gained: 12, lost: 1, reason_changed: 1, only_in_old: 1)\n"
        ));
        assert!(bounded.contains("- Lost Card | unsupported: verb:regressed"));
        assert!(bounded.contains("+ Gained 09 | was unsupported: verb:old"));
        assert!(!bounded.contains("+ Gained 10 "));
        assert!(bounded.contains("... (2 more cards; pass --limit N or --all)"));

        let full = render_diff(&old, &new, usize::MAX, true);
        assert!(full.contains("+ Gained 11 | was unsupported: verb:old"));
        assert!(full.contains("remaining refusals (2 cards, 2 distinct reasons):"));
    }
}
