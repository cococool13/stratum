//! The command palette: every rule, myth, view, theme and action behind one fuzzy search.

use stratum_theme::ThemeId;
use stratum_theme::labels::{category_label, myth_verdict_label, tier_word};
use stratum_types::{MythEntry, OptimizationPath, RiskTier, RuleSpec};

use crate::app::View;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Command,
    Rule,
    Myth,
    PathOrTheme,
    Ledger,
}

/// The chips above the result list. A typed prefix picks one without the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    Commands,
    Rules,
    Myths,
    PathsThemes,
    Ledger,
}

impl Scope {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Commands,
        Self::Rules,
        Self::Myths,
        Self::PathsThemes,
        Self::Ledger,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Commands => "/ Commands",
            Self::Rules => "@ Rules",
            Self::Myths => "Myths",
            Self::PathsThemes => "> Paths and themes",
            Self::Ledger => "! Ledger",
        }
    }

    const fn admits(self, kind: Kind) -> bool {
        match self {
            Self::All => true,
            Self::Commands => matches!(kind, Kind::Command),
            Self::Rules => matches!(kind, Kind::Rule),
            Self::Myths => matches!(kind, Kind::Myth),
            Self::PathsThemes => matches!(kind, Kind::PathOrTheme),
            Self::Ledger => matches!(kind, Kind::Ledger),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Go(View),
    CompilePlan,
    VerifyDryRun,
    RunBenchmark,
    NextTheme,
    SetTheme(ThemeId),
    SetPath(OptimizationPath),
    OpenRule(String),
    OpenMyth(String),
    RevertDryRun,
    ToggleFullscreen,
    Quit,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    /// Right-aligned on the row: the key that does this without the palette, or `Enter`.
    pub hint: String,
    /// Tier of a rule row, for its risk colour.
    pub tier: Option<RiskTier>,
    pub action: Action,
}

fn command(title: &str, detail: &str, hint: &str, action: Action) -> Item {
    Item {
        kind: Kind::Command,
        title: title.into(),
        detail: detail.into(),
        hint: hint.into(),
        tier: None,
        action,
    }
}

/// Everything the palette can reach: actions first, then the full catalog and myth list.
pub fn build_items(rules: &[RuleSpec], myths: &[MythEntry]) -> Vec<Item> {
    let mut items = vec![
        command(
            "Compile and preview plan",
            "Solve a plan for this hardware",
            "Enter",
            Action::CompilePlan,
        ),
        command(
            "Verify dry run",
            "Walk the plan without touching the host",
            "Enter",
            Action::VerifyDryRun,
        ),
        command(
            "Run benchmark",
            "Timer, scheduler wakeup and DRAM latency",
            "Enter",
            Action::RunBenchmark,
        ),
        command(
            "Go to Home",
            "One recommended action",
            "1",
            Action::Go(View::Home),
        ),
        command(
            "Go to Telemetry",
            "Kernel timer, DPC/ISR, CPU Sets",
            "2",
            Action::Go(View::Telemetry),
        ),
        command(
            "Go to Matrix",
            "Every rule, by tier and category",
            "3",
            Action::Go(View::Matrix),
        ),
        command(
            "Go to Ledger",
            "What was applied and how to undo it",
            "4",
            Action::Go(View::Ledger),
        ),
        command(
            "Go to System",
            "Hardware, myths, UEFI, GPU, ISO, session",
            "5",
            Action::Go(View::System),
        ),
        command(
            "Toggle fullscreen",
            "Fill the display",
            "F11",
            Action::ToggleFullscreen,
        ),
        command("Quit Stratum", "Close the window", "Enter", Action::Quit),
    ];
    let path = |title: &str, detail: &str, hint: &str, action: Action| Item {
        kind: Kind::PathOrTheme,
        title: title.into(),
        detail: detail.into(),
        hint: hint.into(),
        tier: None,
        action,
    };
    items.push(path(
        "Path: New PGOS",
        "Stratum picks rules from the trace",
        "Enter",
        Action::SetPath(OptimizationPath::NewPgos),
    ));
    items.push(path(
        "Path: OG Classic",
        "You pick every rule in the Matrix",
        "Enter",
        Action::SetPath(OptimizationPath::OgClassic),
    ));
    items.push(path(
        "Next theme",
        "Cycle Oxide Haze, Moon Haze, Shrine Gate",
        "F2",
        Action::NextTheme,
    ));
    for id in ThemeId::ALL {
        items.push(path(
            &format!("Theme: {}", id.label()),
            &format!("Saved to the shared skin file as {}", id.slug()),
            "Enter",
            Action::SetTheme(id),
        ));
    }
    items.push(Item {
        kind: Kind::Ledger,
        title: "Open ledger timeline".into(),
        detail: "Scrub through recorded actions".into(),
        hint: "4".into(),
        tier: None,
        action: Action::Go(View::Ledger),
    });
    items.push(Item {
        kind: Kind::Ledger,
        title: "Preview rollback".into(),
        detail: "Dry-run revert of every active ledger entry".into(),
        hint: "Enter".into(),
        tier: None,
        action: Action::RevertDryRun,
    });
    for rule in rules {
        items.push(Item {
            kind: Kind::Rule,
            title: rule.title.clone(),
            detail: format!(
                "{}  {}  {}",
                rule.id,
                category_label(rule.category),
                tier_word(rule.tier)
            ),
            hint: "Enter".into(),
            tier: Some(rule.tier),
            action: Action::OpenRule(rule.id.clone()),
        });
    }
    for myth in myths {
        items.push(Item {
            kind: Kind::Myth,
            title: myth.popular_claim.clone(),
            detail: format!("{}  myth  {}", myth.id, myth_verdict_label(myth.verdict)),
            hint: "Enter".into(),
            tier: None,
            action: Action::OpenMyth(myth.id.clone()),
        });
    }
    items
}

/// Splits a raw query into the scope its prefix asks for and the text to match.
pub fn parse_query(raw: &str) -> (Option<Scope>, &str) {
    let trimmed = raw.trim_start();
    let scope = match trimmed.chars().next() {
        Some('/') => Some(Scope::Commands),
        Some('@') => Some(Scope::Rules),
        Some('>') => Some(Scope::PathsThemes),
        Some('!') => Some(Scope::Ledger),
        _ => None,
    };
    match scope {
        Some(_) => (scope, trimmed[1..].trim_start()),
        None => (None, trimmed),
    }
}

/// Subsequence match, case-insensitive. Higher is better; `None` means no match. Runs of
/// adjacent hits and hits at word starts score more, so `dpc` finds "DPC" before "Dispatch".
pub fn fuzzy_score(needle: &str, haystack: &str) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }
    let hay: Vec<char> = haystack.chars().flat_map(char::to_lowercase).collect();
    // A whole-word run wins outright, so `moon` finds "Theme: Moon Haze" and is not spent on
    // the `m` in "Theme".
    let run: Vec<char> = needle.trim().chars().flat_map(char::to_lowercase).collect();
    if run.is_empty() {
        return Some(0);
    }
    if let Some(found) = hay.windows(run.len()).position(|w| w == run.as_slice()) {
        let word_start = found == 0 || !hay[found - 1].is_alphanumeric();
        return Some(run.len() as i32 * 5 + if word_start { 3 } else { 0 });
    }
    let mut score = 0i32;
    let mut at = 0usize;
    let mut last_hit: Option<usize> = None;
    for n in needle.chars().flat_map(char::to_lowercase) {
        if n.is_whitespace() {
            continue;
        }
        let found = hay[at..].iter().position(|h| *h == n)? + at;
        score += 1;
        if last_hit.is_some_and(|l| l + 1 == found) {
            score += 4;
        }
        if found == 0 || !hay[found - 1].is_alphanumeric() {
            score += 3;
        }
        score -= (found - at).min(6) as i32 / 3;
        last_hit = Some(found);
        at = found + 1;
    }
    Some(score)
}

/// Indices into `items` that match, best first. With an empty query the list keeps its order.
pub fn search(items: &[Item], chip: Scope, raw_query: &str) -> Vec<usize> {
    let (prefix, text) = parse_query(raw_query);
    let scope = prefix.unwrap_or(chip);
    // Scattered single letters are not a match: a hit has to average a run or a word start.
    let floor = text.chars().filter(|ch| !ch.is_whitespace()).count() as i32 * 3;
    let strong = |score: i32| (score >= floor).then_some(score);
    let mut hits: Vec<(i32, usize)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| scope.admits(item.kind))
        .filter_map(|(i, item)| {
            let title = fuzzy_score(text, &item.title)
                .and_then(strong)
                .map(|s| s * 2 + 2);
            let detail = fuzzy_score(text, &item.detail).and_then(strong);
            title.max(detail).map(|s| (s, i))
        })
        .collect();
    if !text.is_empty() {
        hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    }
    hits.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn items() -> Vec<Item> {
        build_items(&stratum_catalog::all_rules(), &stratum_catalog::all_myths())
    }

    #[test]
    fn palette_reaches_every_rule_every_myth_and_the_actions() {
        let items = items();
        let count = |k: Kind| items.iter().filter(|i| i.kind == k).count();
        assert_eq!(count(Kind::Rule), 93);
        assert_eq!(count(Kind::Myth), 11);
        assert!(count(Kind::Command) >= 8);
        assert_eq!(count(Kind::PathOrTheme), 6);
        assert_eq!(count(Kind::Ledger), 2);
        // Every row carries a right-aligned hint.
        assert!(items.iter().all(|i| !i.hint.is_empty()));
    }

    #[test]
    fn prefixes_pick_the_scope() {
        assert_eq!(parse_query("/bench"), (Some(Scope::Commands), "bench"));
        assert_eq!(parse_query("@ usb"), (Some(Scope::Rules), "usb"));
        assert_eq!(parse_query(">shrine"), (Some(Scope::PathsThemes), "shrine"));
        assert_eq!(parse_query("!roll"), (Some(Scope::Ledger), "roll"));
        assert_eq!(parse_query("timer"), (None, "timer"));

        let items = items();
        let only = |q: &str, kind: Kind| {
            search(&items, Scope::All, q)
                .iter()
                .all(|i| items[*i].kind == kind)
        };
        assert!(only("@", Kind::Rule));
        assert_eq!(search(&items, Scope::All, "@").len(), 93);
        assert!(only("/", Kind::Command));
        assert!(only(">", Kind::PathOrTheme));
        assert!(only("!", Kind::Ledger));
        assert_eq!(search(&items, Scope::Myths, "").len(), 11);
        assert_eq!(search(&items, Scope::All, "").len(), items.len());
    }

    #[test]
    fn fuzzy_match_is_a_scored_subsequence() {
        assert!(fuzzy_score("xyz", "Compile plan").is_none());
        assert_eq!(fuzzy_score("", "anything"), Some(0));
        let tight = fuzzy_score("bench", "Run benchmark").expect("match");
        let loose = fuzzy_score("bench", "Bar entries, new chart").expect("match");
        assert!(tight > loose, "{tight} vs {loose}");
        // Case does not matter.
        assert_eq!(
            fuzzy_score("SHRINE", "Theme: Shrine Gate"),
            fuzzy_score("shrine", "Theme: Shrine Gate")
        );
    }

    #[test]
    fn typed_queries_find_the_right_row_first() {
        let items = items();
        let first = |q: &str| items[search(&items, Scope::All, q)[0]].action.clone();
        assert_eq!(first(">shrine"), Action::SetTheme(ThemeId::ShrineGate));
        assert_eq!(first("/telemetry"), Action::Go(View::Telemetry));
        assert_eq!(first("!rollback"), Action::RevertDryRun);
        assert_eq!(first("/benchmark"), Action::RunBenchmark);
        // Loose letter soup does not match: no rule is about "dpc" by name.
        assert!(search(&items, Scope::Rules, "usb").len() < 20);
        assert!(search(&items, Scope::All, "zqxj").is_empty());
        // A rule id finds its rule.
        let rule = &stratum_catalog::all_rules()[0];
        assert_eq!(
            first(&format!("@{}", rule.id)),
            Action::OpenRule(rule.id.clone())
        );
    }
}
