//! `stratum watch`: a full-screen live monitor. Four hotkey-titled panels, a braille latency
//! graph, a highlighted-row table with drill-in, and a colon command prompt.

use std::collections::VecDeque;
use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use ratatui::Frame;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Row, Table, TableState, Wrap};
use stratum_probe::BenchmarkReport;
use stratum_session::SessionIsolationPlan;
use stratum_theme::labels::{
    action_kind, action_summary, block_reason_text, category_label, evidence_label,
    group_thousands, myth_verdict_label, short_gpu, tier_color, tier_word, topology_label,
};
use stratum_theme::{Rgb, ThemeId, ThemePalette};
use stratum_types::*;

use crate::render::{host_context, num};
use crate::style::{bar, truncate};
use crate::{braille, reference};

pub struct WatchArgs {
    pub render_once: bool,
    pub width: u16,
    pub height: u16,
    pub fingerprint: Option<PathBuf>,
    pub probe: Option<PathBuf>,
    pub ledger: PathBuf,
}

/// One tick of live latency from this machine.
#[derive(Clone, Copy)]
struct Sample {
    wake_p50_us: f64,
    wake_p99_us: f64,
    timer_resolution_us: Option<f64>,
}

fn take_sample() -> Sample {
    let wake = stratum_probe::run_scheduler_wakeup_bench(120);
    let timer = stratum_probe::run_timer_jitter_bench(10);
    Sample {
        wake_p50_us: wake.p50_us,
        wake_p99_us: wake.p99_us,
        timer_resolution_us: timer.os_timer_resolution_us,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TableMode {
    Catalog,
    Plan,
    Myths,
}

const HISTORY: usize = 240;
const STREAM: usize = 200;

struct App {
    palette: ThemePalette,
    fp: HardwareFingerprint,
    fp_live: bool,
    probe: ProbeReport,
    probe_source: String,
    bench: Option<BenchmarkReport>,
    catalog: Vec<RuleSpec>,
    myths: Vec<MythEntry>,
    plan: ResolvedPlan,
    session: SessionIsolationPlan,
    ledger: Option<LedgerJournal>,
    focus: u8,
    mode: TableMode,
    tier_filter: Option<RiskTier>,
    table: TableState,
    drill: bool,
    prompt: Option<String>,
    message: String,
    samples: VecDeque<Sample>,
    stream: VecDeque<String>,
    quit: bool,
}

fn rgb(c: Rgb) -> Color {
    Color::Rgb(c.0, c.1, c.2)
}

fn clock() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

impl App {
    fn load(args: &WatchArgs, palette: ThemePalette) -> Result<Self, Box<dyn Error>> {
        let (fp, fp_live) = match &args.fingerprint {
            Some(path) => (serde_json::from_str(&fs::read_to_string(path)?)?, true),
            None => match stratum_probe::collect_live_fingerprint() {
                Ok(fp) => (fp, true),
                Err(_) => (
                    reference::fingerprint()
                        .ok_or("bundled reference fingerprint is unreadable")?,
                    false,
                ),
            },
        };
        let (probe, probe_source): (ProbeReport, String) = match &args.probe {
            Some(path) => (
                serde_json::from_str(&fs::read_to_string(path)?)?,
                path.display().to_string(),
            ),
            None => (
                reference::capture().ok_or("bundled reference capture is unreadable")?,
                "COHENPC reference capture".into(),
            ),
        };
        let catalog = stratum_catalog::all_rules();
        let myths = stratum_catalog::all_myths();
        let request = PlanRequest {
            path: OptimizationPath::NewPgos,
            max_tier: RiskTier::Tier2FeatureTradeoff,
            selected_rule_ids: Vec::new(),
            acknowledged_tier3_security: false,
            acknowledged_tier4_typed_confirm: None,
            allow_cbs_breaking: false,
            allow_anti_cheat_conflicts: false,
        };
        let plan = stratum_solver::solve_plan(&fp, Some(&probe), &request, &catalog);
        let session = stratum_session::build_session_isolation_plan(&fp);
        let ledger = args
            .ledger
            .exists()
            .then(|| stratum_ledger::load_or_create(&args.ledger, &fp.hostname).ok())
            .flatten();

        let mut app = Self {
            palette,
            fp,
            fp_live,
            probe,
            probe_source,
            bench: reference::bench(),
            catalog,
            myths,
            plan,
            session,
            ledger,
            focus: 3,
            mode: TableMode::Catalog,
            tier_filter: None,
            table: TableState::default().with_selected(Some(0)),
            drill: false,
            prompt: None,
            message: String::new(),
            samples: VecDeque::with_capacity(HISTORY),
            stream: VecDeque::with_capacity(STREAM),
            quit: false,
        };
        app.log(format!(
            "catalog loaded: {} rules, {} myths",
            app.catalog.len(),
            app.myths.len()
        ));
        app.log(format!(
            "fingerprint: {} ({})",
            app.fp.hostname,
            if app.fp_live {
                "live"
            } else {
                "reference profile"
            }
        ));
        app.log(format!(
            "plan: {} accepted, {} blocked",
            app.plan.ordered_rule_ids.len(),
            app.plan.blocked_rules.len()
        ));
        let finding_lines: Vec<String> = app
            .plan
            .findings
            .iter()
            .map(|f| format!("finding {}", f.code))
            .collect();
        for line in finding_lines {
            app.log(line);
        }
        Ok(app)
    }

    fn log(&mut self, text: String) {
        if self.stream.len() == STREAM {
            self.stream.pop_front();
        }
        self.stream.push_back(format!("{} {text}", clock()));
    }

    fn push_sample(&mut self, s: Sample) {
        if self.samples.len() == HISTORY {
            self.samples.pop_front();
        }
        self.samples.push_back(s);
        self.log(format!(
            "p50 {} p99 {} µs",
            num(s.wake_p50_us, 2),
            num(s.wake_p99_us, 2)
        ));
    }

    fn visible_rules(&self) -> Vec<&RuleSpec> {
        match self.mode {
            TableMode::Catalog => self
                .catalog
                .iter()
                .filter(|r| self.tier_filter.is_none_or(|t| r.tier == t))
                .collect(),
            TableMode::Plan => self
                .plan
                .ordered_rule_ids
                .iter()
                .filter_map(|id| self.catalog.iter().find(|r| &r.id == id))
                .collect(),
            TableMode::Myths => Vec::new(),
        }
    }

    fn row_count(&self) -> usize {
        match self.mode {
            TableMode::Myths => self.myths.len(),
            _ => self.visible_rules().len(),
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let count = self.row_count();
        if count == 0 {
            self.table.select(None);
            return;
        }
        let current = self.table.selected().unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, count as isize - 1) as usize;
        self.table.select(Some(next));
    }

    fn set_mode(&mut self, mode: TableMode) {
        self.mode = mode;
        self.drill = false;
        self.focus = 3;
        *self.table.offset_mut() = 0;
        self.table.select(Some(0));
    }

    fn set_theme(&mut self, id: ThemeId, save: bool) {
        self.palette = id.palette();
        if save {
            self.message = match stratum_theme::set_theme(id) {
                Ok(path) => format!("theme {} saved to {}", id.slug(), path.display()),
                Err(e) => format!("theme {} not saved: {e}", id.slug()),
            };
        } else {
            self.message = format!(
                "theme {} (preview, :theme {} saves it)",
                id.slug(),
                id.slug()
            );
        }
    }

    fn cycle_tier(&mut self) {
        self.tier_filter = match self.tier_filter {
            None => Some(RiskTier::Tier1ProvenSafe),
            Some(RiskTier::Tier1ProvenSafe) => Some(RiskTier::Tier2FeatureTradeoff),
            Some(RiskTier::Tier2FeatureTradeoff) => Some(RiskTier::Tier3SecurityAntiCheatTradeoff),
            Some(RiskTier::Tier3SecurityAntiCheatTradeoff) => Some(RiskTier::Tier4ExtremeRed),
            Some(RiskTier::Tier4ExtremeRed) => None,
        };
        self.set_mode(TableMode::Catalog);
        self.message = match self.tier_filter {
            Some(t) => format!("tier {} only: {}", t.code(), tier_word(t)),
            None => "all tiers".into(),
        };
    }

    fn run_command(&mut self, raw: &str) {
        let mut words = raw.split_whitespace();
        match (words.next(), words.next()) {
            (Some("q" | "quit"), _) => self.quit = true,
            (Some("plan"), _) => {
                self.set_mode(TableMode::Plan);
                self.message = format!(
                    "plan: {} accepted, {} blocked, nothing applied",
                    self.plan.ordered_rule_ids.len(),
                    self.plan.blocked_rules.len()
                );
            }
            (Some("myths"), _) => self.set_mode(TableMode::Myths),
            (Some("catalog"), _) => self.set_mode(TableMode::Catalog),
            (Some("theme"), Some(name)) => match name.parse::<ThemeId>() {
                Ok(id) => self.set_theme(id, true),
                Err(e) => self.message = e.to_string(),
            },
            (Some("theme"), None) => {
                self.message = "usage: :theme oxide-haze | moon-haze | shrine-gate".into();
            }
            (Some(other), _) => {
                self.message =
                    format!("unknown command ':{other}' (try :plan :myths :catalog :theme :q)");
            }
            (None, _) => {}
        }
    }

    fn on_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        if let Some(buffer) = &mut self.prompt {
            match key.code {
                KeyCode::Esc => self.prompt = None,
                KeyCode::Enter => {
                    let command = std::mem::take(buffer);
                    self.prompt = None;
                    self.run_command(&command);
                }
                KeyCode::Backspace => {
                    buffer.pop();
                }
                KeyCode::Char(c) => buffer.push(c),
                _ => {}
            }
            return;
        }
        self.message.clear();
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc => {
                if self.drill {
                    self.drill = false;
                } else {
                    self.quit = true;
                }
            }
            KeyCode::Char(':') => self.prompt = Some(String::new()),
            KeyCode::Char(c @ '1'..='4') => self.focus = c as u8 - b'0',
            KeyCode::Tab => self.focus = self.focus % 4 + 1,
            KeyCode::Char('t') => self.set_theme(self.palette.id.next(), false),
            KeyCode::Char('f') => self.cycle_tier(),
            KeyCode::Char('j') | KeyCode::Down => self.move_selection(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_selection(-1),
            KeyCode::PageDown => self.move_selection(10),
            KeyCode::PageUp => self.move_selection(-10),
            KeyCode::Char('g') | KeyCode::Home => self.move_selection(isize::MIN / 2),
            KeyCode::Char('G') | KeyCode::End => self.move_selection(isize::MAX / 2),
            KeyCode::Enter => {
                self.focus = 3;
                self.drill = self.row_count() > 0;
            }
            _ => {}
        }
    }
}

struct Paint {
    ink: Style,
    secondary: Style,
    muted: Style,
    hot: Style,
}

impl Paint {
    fn of(p: &ThemePalette) -> Self {
        Self {
            ink: Style::new().fg(rgb(p.ink_primary)),
            secondary: Style::new().fg(rgb(p.ink_secondary)),
            muted: Style::new().fg(rgb(p.ink_muted)),
            hot: Style::new().fg(rgb(p.accent_hot)),
        }
    }
}

fn panel<'a>(app: &App, key: u8, title: &str) -> Block<'a> {
    let p = &app.palette;
    let focused = app.focus == key;
    let border = if focused { p.accent_hot } else { p.ink_muted };
    let title_style = if focused {
        Style::new()
            .fg(rgb(p.ink_primary))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(rgb(p.ink_secondary))
    };
    Block::bordered()
        .border_style(Style::new().fg(rgb(border)))
        .title(Line::from(vec![
            Span::raw(" "),
            Span::styled(
                format!("[{key}]"),
                Style::new()
                    .fg(rgb(p.accent_hot))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" {title} "), title_style),
        ]))
}

fn id_span(ids: &[u32]) -> String {
    match (ids.first(), ids.last()) {
        (Some(a), Some(b)) if a != b => format!("{a}-{b}"),
        (Some(a), _) => a.to_string(),
        _ => String::new(),
    }
}

fn draw_topology(f: &mut Frame, app: &App, area: Rect) {
    let paint = Paint::of(&app.palette);
    let block = panel(app, 1, "Topology & CPU Sets");
    let inner_w = area.width.saturating_sub(4) as usize;
    let fp = &app.fp;
    let mut lines = vec![
        Line::styled(
            truncate(&fp.cpu.brand, inner_w),
            paint.ink.add_modifier(Modifier::BOLD),
        ),
        Line::styled(
            format!(
                "{} cores, {} threads, {}",
                fp.cpu.physical_cores,
                fp.cpu.logical_processors,
                topology_label(fp.cpu.topology_class)
            ),
            paint.secondary,
        ),
        Line::raw(""),
    ];

    let hybrid = fp.cpu.topology_class == CpuTopologyClass::IntelHybridPE;
    let top_class = fp
        .cpu
        .cpu_set_groups
        .iter()
        .map(|g| g.efficiency_class)
        .max()
        .unwrap_or(0);
    for group in &fp.cpu.cpu_set_groups {
        let name = if hybrid {
            if group.efficiency_class == top_class {
                "P"
            } else {
                "E"
            }
            .to_string()
        } else if group.is_vcache_ccd {
            "V".to_string()
        } else {
            format!("{}", group.id)
        };
        let is_game = group
            .logical_processors
            .first()
            .is_some_and(|lp| app.session.game_cpu_set_ids.contains(lp));
        let is_background = group
            .logical_processors
            .first()
            .is_some_and(|lp| app.session.background_cpu_set_ids.contains(lp));
        let role = if is_game {
            "game"
        } else if is_background {
            "background"
        } else {
            "shared"
        };
        let cells = group
            .logical_processors
            .len()
            .min(inner_w.saturating_sub(22));
        lines.push(Line::from(vec![
            Span::styled(format!("{name:<2}"), paint.muted),
            Span::styled(
                if is_game { "■" } else { "□" }.repeat(cells),
                if is_game { paint.hot } else { paint.secondary },
            ),
            Span::styled(
                format!("  {}", id_span(&group.logical_processors)),
                paint.ink,
            ),
            Span::styled(format!("  {role}"), paint.muted),
        ]));
    }
    if fp.cpu.cpu_set_groups.is_empty() {
        lines.push(Line::styled(
            "CPU Sets not reported on this host",
            paint.muted,
        ));
    }
    lines.push(Line::raw(""));

    let row = |label: &str, value: String| {
        Line::from(vec![
            Span::styled(format!("{label:<5}"), paint.muted),
            Span::styled(truncate(&value, inner_w.saturating_sub(5)), paint.ink),
        ])
    };
    if let Some(gpu) = fp.gpus.first() {
        lines.push(row(
            "GPU",
            format!(
                "{}, MSI {}, ReBAR {}",
                short_gpu(&gpu.name),
                if gpu.msi_enabled { "on" } else { "off" },
                match gpu.rebar_enabled {
                    Some(true) => "on",
                    Some(false) => "off",
                    None => "unknown",
                }
            ),
        ));
    }
    let high_poll = fp
        .usb_controllers
        .iter()
        .filter(|u| u.attached_high_polling_hid)
        .count();
    lines.push(row(
        "USB",
        format!(
            "{} xHCI, {} with a high-polling HID",
            fp.usb_controllers.len(),
            high_poll
        ),
    ));
    if let Some(nic) = fp.network_adapters.first() {
        lines.push(row(
            "NIC",
            format!(
                "{}, moderation {}",
                nic.name.replace("(R)", ""),
                nic.interrupt_moderation.as_deref().unwrap_or("unknown")
            ),
        ));
    }
    lines.push(row(
        "UEFI",
        format!(
            "Secure Boot {}, HVCI {}",
            if fp.uefi.secure_boot_enabled {
                "on"
            } else {
                "off"
            },
            if fp.uefi.hvci_running { "on" } else { "off" }
        ),
    ));
    f.render_widget(Paragraph::new(lines).block(block), area);
}

fn draw_latency(f: &mut Frame, app: &App, area: Rect) {
    let paint = Paint::of(&app.palette);
    let block = panel(app, 2, "DPC/ISR & Latency");
    let inner = block.inner(area);
    f.render_widget(block, area);
    if inner.height < 4 || inner.width < 30 {
        return;
    }
    let inner = Rect {
        x: inner.x + 1,
        width: inner.width - 2,
        ..inner
    };
    let w = inner.width as usize;

    let mut drivers: Vec<(&str, &DriverLatencyStat)> = Vec::new();
    drivers.extend(app.probe.dpc_stats.iter().take(3).map(|s| ("DPC", s)));
    drivers.extend(app.probe.isr_stats.iter().take(2).map(|s| ("ISR", s)));
    let budget = (inner.height as usize).saturating_sub(5);
    drivers.truncate(budget.min(5));
    let graph_h = (inner.height as usize)
        .saturating_sub(drivers.len() + 3)
        .max(1);

    let latest = app.samples.back();
    let mut lines = vec![Line::from(vec![
        Span::styled("wakeup p99 ", paint.muted),
        Span::styled(
            latest.map_or("…".into(), |s| num(s.wake_p99_us, 2)),
            paint.hot.add_modifier(Modifier::BOLD),
        ),
        Span::styled(" µs", paint.secondary),
        Span::styled(
            latest.map_or(String::new(), |s| {
                format!("   p50 {} µs", num(s.wake_p50_us, 2))
            }),
            paint.secondary,
        ),
        Span::styled("   live, this machine", paint.muted),
    ])];
    let series: Vec<f64> = app.samples.iter().map(|s| s.wake_p99_us).collect();
    for row in braille::graph(&series, w, graph_h) {
        lines.push(Line::styled(row, paint.hot));
    }

    lines.push(Line::styled(
        truncate(
            &format!(
                "kernel time by module, {}, {} s",
                app.probe_source, app.probe.duration_seconds
            ),
            w,
        ),
        paint.muted,
    ));
    let max_ms = drivers.iter().map(|d| d.1.total_ms).fold(0.0_f64, f64::max);
    let name_w = drivers
        .iter()
        .map(|d| d.1.module_name.chars().count())
        .max()
        .unwrap_or(0);
    let tail_w = 26;
    let bar_w = w.saturating_sub(4 + name_w + 2 + tail_w).clamp(4, 40);
    let secs = f64::from(app.probe.duration_seconds.max(1));
    for (kind, stat) in &drivers {
        let rate = (stat.count as f64 / secs).round() as u64;
        lines.push(Line::from(vec![
            Span::styled(format!("{kind} "), paint.muted),
            Span::styled(format!("{:<name_w$}  ", stat.module_name), paint.ink),
            Span::styled(bar(stat.total_ms, max_ms, bar_w), paint.hot),
            Span::styled(
                format!(
                    "{:>10}/s {:>9} ms",
                    group_thousands(rate),
                    num(stat.total_ms, 2)
                ),
                paint.ink,
            ),
        ]));
    }

    let timer = latest
        .and_then(|s| s.timer_resolution_us)
        .map(|v| (v, "live"))
        .or_else(|| {
            app.bench
                .as_ref()
                .and_then(|b| b.timer_jitter.os_timer_resolution_us)
                .map(|v| (v, "COHENPC"))
        });
    let mut tail = Vec::new();
    if let Some((value, source)) = timer {
        tail.push(format!("kernel timer {} µs ({source})", num(value, 1)));
    }
    if let Some(b) = &app.bench {
        tail.push(format!(
            "DRAM {} ns/hop (COHENPC)",
            num(b.memory_latency.ns_per_hop, 2)
        ));
    }
    lines.push(Line::styled(
        truncate(&tail.join("   "), w),
        paint.secondary,
    ));
    f.render_widget(Paragraph::new(lines), inner);
}

fn detail_lines(app: &App, rule: &RuleSpec) -> Vec<Line<'static>> {
    let paint = Paint::of(&app.palette);
    let mut lines = vec![
        Line::styled(rule.title.clone(), paint.ink.add_modifier(Modifier::BOLD)),
        Line::from(vec![
            Span::styled(
                tier_word(rule.tier),
                Style::new().fg(rgb(tier_color(&app.palette, rule.tier))),
            ),
            Span::styled(
                format!(
                    "  {}  {}  {}",
                    category_label(rule.category),
                    evidence_label(rule.evidence_status),
                    if rule.requires_reboot {
                        "reboot"
                    } else {
                        "no reboot"
                    }
                ),
                paint.secondary,
            ),
        ]),
        Line::raw(""),
        Line::styled(rule.summary.clone(), paint.ink),
        Line::raw(""),
        Line::styled(rule.rationale.clone(), paint.secondary),
    ];
    if let Some(warning) = &rule.tradeoff_warning {
        lines.push(Line::raw(""));
        lines.push(Line::styled(
            format!("Trade-off: {warning}"),
            Style::new().fg(rgb(app.palette.warning)),
        ));
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::styled("Rollback  ", paint.muted),
        Span::styled(rule.rollback_description.clone(), paint.secondary),
    ]));
    lines.push(Line::from(vec![
        Span::styled("Actions   ", paint.muted),
        Span::styled(
            rule.actions
                .iter()
                .map(action_kind)
                .collect::<Vec<_>>()
                .join(", "),
            paint.secondary,
        ),
    ]));
    if let Some(blocked) = app.plan.blocked_rules.iter().find(|b| b.rule_id == rule.id) {
        let why: Vec<String> = blocked.reasons.iter().map(block_reason_text).collect();
        lines.push(Line::from(vec![
            Span::styled("Blocked   ", paint.muted),
            Span::styled(why.join("; "), Style::new().fg(rgb(app.palette.caution))),
        ]));
    }
    lines
}

fn draw_table(f: &mut Frame, app: &mut App, area: Rect) {
    let p = app.palette;
    let paint = Paint::of(&p);
    let total = app.catalog.len();
    let title = match (app.mode, app.tier_filter) {
        (TableMode::Catalog, None) => format!("Catalog ({total} Rules)"),
        (TableMode::Catalog, Some(t)) => format!(
            "Catalog ({total} Rules), tier {}: {}",
            t.code(),
            app.visible_rules().len()
        ),
        (TableMode::Plan, _) => format!(
            "Plan ({} accepted, {} blocked)",
            app.plan.ordered_rule_ids.len(),
            app.plan.blocked_rules.len()
        ),
        (TableMode::Myths, _) => format!("Myths ({})", app.myths.len()),
    };
    let block = panel(app, 3, &title);
    let selected = app.table.selected().unwrap_or(0);

    if app.drill {
        let lines = match app.mode {
            TableMode::Myths => app.myths.get(selected).map(|m| {
                vec![
                    Line::styled(
                        m.popular_claim.clone(),
                        paint.ink.add_modifier(Modifier::BOLD),
                    ),
                    Line::styled(
                        myth_verdict_label(m.verdict),
                        Style::new().fg(rgb(p.danger)),
                    ),
                    Line::raw(""),
                    Line::styled(m.kernel_truth.clone(), paint.ink),
                    Line::raw(""),
                    Line::from(vec![
                        Span::styled("Seen in  ", paint.muted),
                        Span::styled(m.found_in_tools.join(", "), paint.secondary),
                    ]),
                ]
            }),
            _ => app
                .visible_rules()
                .get(selected)
                .map(|rule| detail_lines(app, rule)),
        };
        let block = block.title_bottom(Line::styled(" Esc back ", paint.muted));
        f.render_widget(
            Paragraph::new(lines.unwrap_or_default())
                .wrap(Wrap { trim: true })
                .block(block),
            area,
        );
        return;
    }

    let header_style = paint.muted;
    let highlight = Style::new()
        .bg(rgb(p.elevated))
        .fg(rgb(p.ink_primary))
        .add_modifier(Modifier::BOLD);
    let (header, rows, widths): (Row, Vec<Row>, Vec<Constraint>) = if app.mode == TableMode::Myths {
        let rows = app
            .myths
            .iter()
            .map(|m| {
                Row::new(vec![
                    Span::styled(
                        myth_verdict_label(m.verdict),
                        Style::new().fg(rgb(p.danger)),
                    ),
                    Span::styled(m.popular_claim.clone(), paint.ink),
                ])
            })
            .collect();
        (
            Row::new(vec!["Verdict", "Popular claim"]),
            rows,
            vec![Constraint::Length(12), Constraint::Min(20)],
        )
    } else {
        let rows = app
            .visible_rules()
            .iter()
            .map(|r| {
                Row::new(vec![
                    Span::styled(r.id.clone(), paint.ink),
                    Span::styled(category_label(r.category), paint.secondary),
                    Span::styled(
                        tier_word(r.tier),
                        Style::new().fg(rgb(tier_color(&p, r.tier))),
                    ),
                    Span::styled(evidence_label(r.evidence_status), paint.secondary),
                    Span::styled(action_summary(r), paint.secondary),
                ])
            })
            .collect();
        // Fixed columns keep their words whole; the rule id takes what is left.
        let inner = area.width.saturating_sub(3);
        let mut widths = vec![
            Constraint::Fill(1),
            Constraint::Length(9),
            Constraint::Length(9),
        ];
        let mut head = vec!["Rule", "Category", "Risk"];
        if inner >= 64 {
            widths.push(Constraint::Length(14));
            head.push("Evidence");
        }
        if inner >= 100 {
            widths.push(Constraint::Length(18));
            head.push("Action");
        }
        (Row::new(head), rows, widths)
    };
    let table = Table::new(rows, widths)
        .header(header.style(header_style))
        .row_highlight_style(highlight)
        .highlight_symbol(Span::styled("▌", Style::new().fg(rgb(p.accent_hot))))
        .column_spacing(2)
        .block(block);
    f.render_stateful_widget(table, area, &mut app.table);
}

fn draw_ledger(f: &mut Frame, app: &App, area: Rect) {
    let paint = Paint::of(&app.palette);
    let block = panel(app, 4, "Ledger & Stream");
    let inner = block.inner(area);
    f.render_widget(block, area);
    if inner.height < 2 || inner.width < 12 {
        return;
    }
    let inner = Rect {
        x: inner.x + 1,
        width: inner.width - 2,
        ..inner
    };
    let w = inner.width as usize;
    let mut lines = Vec::new();
    match &app.ledger {
        Some(journal) if !journal.entries.is_empty() => {
            let active = journal
                .entries
                .iter()
                .filter(|e| e.rolled_back_at.is_none())
                .count();
            lines.push(Line::styled(
                format!("{} ledger entries, {active} active", journal.entries.len()),
                paint.ink,
            ));
            for entry in journal.entries.iter().rev().take(4) {
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("{} ", entry.applied_at.format("%m-%d %H:%M")),
                        paint.muted,
                    ),
                    Span::styled(
                        format!("{:<9} ", tier_word(entry.tier)),
                        Style::new().fg(rgb(tier_color(&app.palette, entry.tier))),
                    ),
                    Span::styled(
                        truncate(&entry.rule_id, w.saturating_sub(22)),
                        paint.secondary,
                    ),
                ]));
            }
        }
        _ => lines.push(Line::styled(
            "Ledger empty: no live apply recorded.",
            paint.secondary,
        )),
    }
    lines.push(Line::styled(
        "─".repeat(w),
        Style::new().fg(rgb(app.palette.hairline)),
    ));
    let room = (inner.height as usize).saturating_sub(lines.len());
    let skip = app.stream.len().saturating_sub(room);
    for entry in app.stream.iter().skip(skip) {
        let (time, text) = entry.split_at(entry.len().min(8));
        lines.push(Line::from(vec![
            Span::styled(time.to_string(), paint.muted),
            Span::styled(truncate(text, w.saturating_sub(8)), paint.secondary),
        ]));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw(f: &mut Frame, app: &mut App) {
    let p = app.palette;
    let paint = Paint::of(&p);
    let area = f.area();
    f.render_widget(
        Block::new().style(Style::new().bg(rgb(p.background)).fg(rgb(p.ink_primary))),
        area,
    );
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(6),
        Constraint::Length(1),
    ])
    .areas(area);
    let [top, bottom] =
        Layout::vertical([Constraint::Percentage(44), Constraint::Percentage(56)]).areas(body);
    let [a1, a2] =
        Layout::horizontal([Constraint::Percentage(38), Constraint::Percentage(62)]).areas(top);
    let [a3, a4] =
        Layout::horizontal([Constraint::Percentage(64), Constraint::Percentage(36)]).areas(bottom);

    let theme = format!("theme {} ", p.id.slug());
    let context = format!(
        "{}{}",
        host_context(&app.fp),
        if app.fp_live {
            ""
        } else {
            " (reference profile)"
        }
    );
    let used = 16 + 11 + theme.chars().count();
    let context = truncate(&context, (head.width as usize).saturating_sub(used));
    let gap = (head.width as usize).saturating_sub(used + context.chars().count());
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" STRATUM", paint.ink.add_modifier(Modifier::BOLD)),
            Span::styled(" watch  ", paint.hot),
            Span::styled(
                "[DRY-RUN]",
                Style::new().fg(rgb(p.safe)).add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("  {context}"), paint.secondary),
            Span::raw(" ".repeat(gap)),
            Span::styled(theme, paint.muted),
        ])),
        head,
    );

    draw_topology(f, app, a1);
    draw_latency(f, app, a2);
    draw_table(f, app, a3);
    draw_ledger(f, app, a4);

    let foot_line = if let Some(buffer) = &app.prompt {
        Line::from(vec![
            Span::styled(" :", paint.hot.add_modifier(Modifier::BOLD)),
            Span::styled(buffer.clone(), paint.ink),
            Span::styled("▏", paint.hot),
            Span::styled("  plan  myths  catalog  theme <name>  q", paint.muted),
        ])
    } else if !app.message.is_empty() {
        Line::styled(format!(" {}", app.message), paint.secondary)
    } else {
        let key = |k: &'static str, what: &'static str| {
            vec![
                Span::styled(format!(" {k}"), paint.hot),
                Span::styled(format!(" {what} "), paint.muted),
            ]
        };
        Line::from(
            [
                key("1-4", "panel"),
                key("j/k", "move"),
                key("Enter", "open"),
                key(":", "command"),
                key("t", "theme"),
                key("f", "tier"),
                key("q", "quit"),
            ]
            .concat(),
        )
    };
    f.render_widget(Paragraph::new(foot_line), foot);
}

/// Serializes a rendered frame as text, with truecolor escapes when `ansi` is set.
fn buffer_to_string(buf: &Buffer, ansi: bool) -> String {
    let mut out = String::new();
    for y in 0..buf.area.height {
        let mut line = String::new();
        let mut last: Option<(Color, Color, bool)> = None;
        for x in 0..buf.area.width {
            let cell = &buf[(x, y)];
            if ansi {
                let style = (cell.fg, cell.bg, cell.modifier.contains(Modifier::BOLD));
                if last != Some(style) {
                    line.push_str("\x1b[0m");
                    if let Color::Rgb(r, g, b) = style.0 {
                        line.push_str(&format!("\x1b[38;2;{r};{g};{b}m"));
                    }
                    if let Color::Rgb(r, g, b) = style.1 {
                        line.push_str(&format!("\x1b[48;2;{r};{g};{b}m"));
                    }
                    if style.2 {
                        line.push_str("\x1b[1m");
                    }
                    last = Some(style);
                }
            }
            line.push_str(cell.symbol());
        }
        if ansi {
            line.push_str("\x1b[0m");
            out.push_str(&line);
        } else {
            out.push_str(line.trim_end());
        }
        out.push('\n');
    }
    out
}

fn spawn_sampler() -> Receiver<Sample> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        while tx.send(take_sample()).is_ok() {
            thread::sleep(Duration::from_millis(700));
        }
    });
    rx
}

pub fn run(args: &WatchArgs, palette: ThemePalette, ansi: bool) -> Result<(), Box<dyn Error>> {
    let mut app = App::load(args, palette)?;

    if args.render_once {
        for _ in 0..12 {
            app.push_sample(take_sample());
        }
        let mut terminal =
            Terminal::new(TestBackend::new(args.width.max(60), args.height.max(20)))?;
        terminal.draw(|f| draw(f, &mut app))?;
        print!("{}", buffer_to_string(terminal.backend().buffer(), ansi));
        return Ok(());
    }

    let samples = spawn_sampler();
    let mut terminal = ratatui::try_init()?;
    let outcome = (|| -> Result<(), Box<dyn Error>> {
        while !app.quit {
            while let Ok(sample) = samples.try_recv() {
                app.push_sample(sample);
            }
            terminal.draw(|f| draw(f, &mut app))?;
            if event::poll(Duration::from_millis(150))?
                && let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
            {
                app.on_key(key);
            }
        }
        Ok(())
    })();
    ratatui::restore();
    outcome
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn test_app() -> App {
        let args = WatchArgs {
            render_once: true,
            width: 120,
            height: 40,
            fingerprint: None,
            probe: None,
            ledger: PathBuf::from("/nonexistent/stratum-ledger.json"),
        };
        App::load(&args, ThemeId::OxideHaze.palette()).expect("app loads")
    }

    fn frame(app: &mut App) -> String {
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).expect("terminal");
        terminal.draw(|f| draw(f, app)).expect("draw");
        buffer_to_string(terminal.backend().buffer(), false)
    }

    fn press(app: &mut App, code: KeyCode) {
        app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn type_command(app: &mut App, command: &str) {
        press(app, KeyCode::Char(':'));
        for c in command.chars() {
            press(app, KeyCode::Char(c));
        }
        press(app, KeyCode::Enter);
    }

    #[test]
    fn frame_has_four_hotkey_panels_and_real_numbers() {
        let mut app = test_app();
        app.push_sample(Sample {
            wake_p50_us: 0.15,
            wake_p99_us: 0.25,
            timer_resolution_us: None,
        });
        let text = frame(&mut app);
        for title in [
            "[1] Topology & CPU Sets",
            "[2] DPC/ISR & Latency",
            "[3] Catalog (93 Rules)",
            "[4] Ledger & Stream",
        ] {
            assert!(text.contains(title), "missing panel title {title}\n{text}");
        }
        assert!(text.contains("[DRY-RUN]"));
        assert!(text.contains("Wdf01000.sys"));
        assert!(text.contains("11,202/s"));
        assert!(text.contains("267.26 ms"));
        assert!(text.contains("500.0 µs"));
        assert!(text.contains("31.67 ns/hop"));
        assert!(text.contains("0.25"));
    }

    #[test]
    fn colon_commands_switch_views_and_quit() {
        let mut app = test_app();
        type_command(&mut app, "plan");
        assert!(app.mode == TableMode::Plan);
        assert!(frame(&mut app).contains("[3] Plan ("));
        type_command(&mut app, "myths");
        assert!(frame(&mut app).contains("[3] Myths (11)"));
        type_command(&mut app, "bogus");
        assert!(app.message.contains("unknown command"));
        type_command(&mut app, "q");
        assert!(app.quit);
    }

    #[test]
    fn hotkeys_cycle_theme_filter_tier_and_drill_in() {
        let mut app = test_app();
        press(&mut app, KeyCode::Char('t'));
        assert_eq!(app.palette.id, ThemeId::MoonHaze);
        press(&mut app, KeyCode::Char('t'));
        assert_eq!(app.palette.id, ThemeId::ShrineGate);
        press(&mut app, KeyCode::Char('t'));
        assert_eq!(app.palette.id, ThemeId::OxideHaze);

        press(&mut app, KeyCode::Char('f'));
        assert_eq!(app.tier_filter, Some(RiskTier::Tier1ProvenSafe));
        assert!(
            app.visible_rules()
                .iter()
                .all(|r| r.tier == RiskTier::Tier1ProvenSafe)
        );

        press(&mut app, KeyCode::Char('j'));
        assert_eq!(app.table.selected(), Some(1));
        press(&mut app, KeyCode::Enter);
        assert!(app.drill);
        assert!(frame(&mut app).contains("Rollback"));
        press(&mut app, KeyCode::Esc);
        assert!(!app.drill && !app.quit);
        press(&mut app, KeyCode::Esc);
        assert!(app.quit);
    }

    #[test]
    fn number_keys_move_focus() {
        let mut app = test_app();
        press(&mut app, KeyCode::Char('2'));
        assert_eq!(app.focus, 2);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, 3);
    }
}
