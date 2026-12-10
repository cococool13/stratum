//! App state, the OS-shell frame (canvas, top bar, hint bar), keys, and the command palette.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::SystemTime;

use eframe::egui::{
    self, Align, Align2, Color32, Context, Frame, Key, Layout, Margin, Modifiers, Pos2, Rect,
    RichText, Sense, StrokeKind, Ui, UiBuilder, Vec2,
};
use stratum_executor::{ApplyReport, RevertReport};
use stratum_probe::BenchmarkReport;
use stratum_theme::labels::{short_cpu, short_gpu};
use stratum_theme::{Rgb, ThemeId};
use stratum_types::{
    LedgerJournal, MythEntry, OptimizationPath, PlanRequest, ProbeReport, ResolvedPlan, RiskTier,
    RuleCategory, RuleSpec,
};

use crate::capture::Capture;
use crate::data::{Data, Sample, Sampler};
use crate::palette::{self, Action, Item, Scope};
use crate::skin::{Skin, c, ca, line, mono, sans};
use crate::widgets;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Home,
    Telemetry,
    Matrix,
    Ledger,
    System,
}

impl View {
    pub const ALL: [Self; 5] = [
        Self::Home,
        Self::Telemetry,
        Self::Matrix,
        Self::Ledger,
        Self::System,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Telemetry => "Telemetry",
            Self::Matrix => "Matrix",
            Self::Ledger => "Ledger",
            Self::System => "System",
        }
    }
}

pub const TIERS: [RiskTier; 4] = [
    RiskTier::Tier1ProvenSafe,
    RiskTier::Tier2FeatureTradeoff,
    RiskTier::Tier3SecurityAntiCheatTradeoff,
    RiskTier::Tier4ExtremeRed,
];

/// Command-line options, parsed by hand to keep the binary small.
#[derive(Debug, Default, Clone)]
pub struct Options {
    pub theme: Option<String>,
    pub capture: Option<PathBuf>,
    pub ledger: Option<PathBuf>,
}

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    pub query: String,
    pub chip: usize,
    pub cursor: usize,
    pub focus_pending: bool,
}

#[derive(Default)]
pub struct ScewinState {
    pub nvram_path: String,
    pub question: String,
    pub option: String,
    pub typed: String,
    pub result: Option<Result<stratum_uefi::ScewinPatchPlan, String>>,
}

pub struct App {
    pub skin: Skin,
    pub theme: ThemeId,
    /// False in capture runs, so smoke tests never rewrite the user's skin file.
    save_theme: bool,
    /// `--theme` pins the look for this run; the skin file is then not followed.
    theme_pinned: bool,
    skin_file_seen: Option<SystemTime>,
    skin_file_checked_at: f64,

    pub data: Data,
    pub catalog: Vec<RuleSpec>,
    pub myths: Vec<MythEntry>,
    pub view: View,

    pub path: OptimizationPath,
    pub max_tier: RiskTier,
    /// Rules picked by hand on the OG Classic path.
    pub chosen: BTreeSet<String>,
    pub tier3_ack: bool,
    pub tier4_typed: String,
    pub tier4_unlocked: bool,
    pub plan: ResolvedPlan,
    pub preview_open: bool,
    /// LIVE is never the starting state: opening the app cannot change the host.
    pub live_armed: bool,
    pub outcome: Option<Result<ApplyReport, String>>,

    pub pal: PaletteState,
    pal_items: Vec<Item>,

    pub metric: usize,
    pub scrub: usize,
    pub scrub_follow: bool,
    pub samples: Vec<Sample>,
    sampler: Sampler,
    pub bench: Option<BenchmarkReport>,
    bench_rx: Option<Receiver<BenchmarkReport>>,
    probe_rx: Option<Receiver<Result<ProbeReport, String>>>,

    pub tier_filter: usize,
    pub category: Option<RuleCategory>,
    pub cursor_rule: Option<String>,
    pub scroll_to_cursor: bool,

    pub ledger_path: PathBuf,
    pub journal: Option<LedgerJournal>,
    pub ledger_scrub: usize,
    pub revert: Option<Result<RevertReport, String>>,

    pub section: usize,
    pub myth_open: Option<String>,
    pub scewin: ScewinState,

    toast: Option<(String, f64)>,
    capture: Option<Capture>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, options: Options, data: Data) -> Self {
        let (palette, theme_note) = match stratum_theme::resolve(options.theme.as_deref()) {
            Ok(p) => (p, None),
            Err(e) => (ThemeId::default().palette(), Some(e.to_string())),
        };
        let catalog = stratum_catalog::all_rules();
        let myths = stratum_catalog::all_myths();
        let ledger_path = options
            .ledger
            .clone()
            .unwrap_or_else(|| PathBuf::from("stratum-ledger.json"));
        let mut app = Self {
            skin: Skin::new(&cc.egui_ctx, palette),
            theme: palette.id,
            save_theme: options.capture.is_none(),
            theme_pinned: options.theme.is_some(),
            skin_file_seen: skin_file_mtime(),
            skin_file_checked_at: 0.0,
            pal_items: palette::build_items(&catalog, &myths),
            plan: empty_plan(&data),
            data,
            catalog,
            myths,
            view: View::Home,
            path: OptimizationPath::NewPgos,
            max_tier: RiskTier::Tier2FeatureTradeoff,
            chosen: BTreeSet::new(),
            tier3_ack: false,
            tier4_typed: String::new(),
            tier4_unlocked: false,
            preview_open: false,
            live_armed: false,
            outcome: None,
            pal: PaletteState::default(),
            metric: 1,
            scrub: 0,
            scrub_follow: true,
            samples: Vec::new(),
            sampler: Sampler::spawn(cc.egui_ctx.clone()),
            bench: None,
            bench_rx: None,
            probe_rx: None,
            tier_filter: 0,
            category: None,
            cursor_rule: None,
            scroll_to_cursor: false,
            journal: None,
            ledger_path,
            ledger_scrub: 0,
            revert: None,
            section: 0,
            myth_open: None,
            scewin: ScewinState::default(),
            toast: theme_note.map(|n| (n, 0.0)),
            capture: options.capture.map(Capture::new),
        };
        app.resolve();
        app.reload_ledger();
        app
    }

    // -----------------------------------------------------------------------------------------
    // State changes
    // -----------------------------------------------------------------------------------------

    /// Re-solves the plan from the current path, ceiling, picks and acknowledgements.
    pub fn resolve(&mut self) {
        let og = self.path == OptimizationPath::OgClassic;
        let request = PlanRequest {
            path: self.path,
            max_tier: self.max_tier,
            selected_rule_ids: if og {
                self.chosen.iter().cloned().collect()
            } else {
                Vec::new()
            },
            acknowledged_tier3_security: self.tier3_ack,
            acknowledged_tier4_typed_confirm: self
                .tier4_unlocked
                .then(|| stratum_solver::TIER4_CONFIRM_TOKEN.to_string()),
            allow_cbs_breaking: false,
            allow_anti_cheat_conflicts: false,
        };
        let mut plan = stratum_solver::solve_plan(
            &self.data.fp,
            self.data.probe_for_plan(),
            &request,
            &self.catalog,
        );
        if og && self.chosen.is_empty() {
            // The solver reads "no picks" as "everything under the ceiling"; on the manual path
            // nothing picked means nothing planned.
            plan.ordered_rule_ids.clear();
            plan.blocked_rules.clear();
            plan.mandatory_backups_required.clear();
            plan.requires_reboot = false;
        }
        self.plan = plan;
        self.outcome = None;
    }

    pub fn rule(&self, id: &str) -> Option<&RuleSpec> {
        self.catalog.iter().find(|r| r.id == id)
    }

    /// Reads the ledger if one exists. Never creates it.
    pub fn reload_ledger(&mut self) {
        self.journal = self
            .ledger_path
            .exists()
            .then(|| stratum_ledger::load_or_create(&self.ledger_path, &self.data.fp.hostname).ok())
            .flatten();
    }

    pub fn say(&mut self, ctx: &Context, text: impl Into<String>) {
        self.toast = Some((text.into(), ctx.input(|i| i.time)));
    }

    pub fn set_theme(&mut self, ctx: &Context, id: ThemeId) {
        self.theme = id;
        self.skin.set(ctx, id.palette());
        if self.save_theme {
            match stratum_theme::set_theme(id) {
                Ok(_) => self.skin_file_seen = skin_file_mtime(),
                Err(e) => self.say(ctx, format!("Theme not saved: {e}")),
            }
        }
    }

    /// Dry run unless LIVE was armed by hand. Dry runs write nothing, not even the ledger.
    pub fn run_plan(&mut self, ctx: &Context) {
        let dry_run = !self.live_armed;
        let result =
            stratum_executor::execute_plan(&self.plan, &self.catalog, &self.ledger_path, dry_run)
                .map_err(|e| e.to_string());
        if let Ok(report) = &result {
            let verb = if report.dry_run {
                "Dry run verified"
            } else {
                "Applied"
            };
            self.say(ctx, format!("{verb}: {} rules", report.rules_processed));
        }
        self.outcome = Some(result);
        if !dry_run {
            self.live_armed = false;
            self.reload_ledger();
        }
    }

    pub fn run_revert(&mut self, ctx: &Context, dry_run: bool) {
        let result =
            stratum_executor::revert_all(&self.ledger_path, dry_run).map_err(|e| e.to_string());
        if let Ok(report) = &result {
            let verb = if report.dry_run {
                "Rollback previewed"
            } else {
                "Rolled back"
            };
            self.say(ctx, format!("{verb}: {} entries", report.entries_reverted));
        }
        self.revert = Some(result);
        if !dry_run {
            self.live_armed = false;
            self.reload_ledger();
        }
    }

    pub fn start_benchmark(&mut self, ctx: &Context) {
        if self.bench_rx.is_none() {
            self.bench_rx = Some(crate::data::spawn_benchmark(ctx.clone()));
        }
    }

    pub const fn benchmark_running(&self) -> bool {
        self.bench_rx.is_some()
    }

    pub fn start_live_probe(&mut self, ctx: &Context) {
        if self.probe_rx.is_none() {
            self.probe_rx = Some(crate::data::spawn_live_probe(ctx.clone(), 10));
        }
    }

    pub const fn probe_running(&self) -> bool {
        self.probe_rx.is_some()
    }

    pub fn open_rule(&mut self, id: &str) {
        self.view = View::Matrix;
        self.tier_filter = 0;
        self.category = None;
        self.cursor_rule = Some(id.to_string());
        self.scroll_to_cursor = true;
    }

    pub fn act(&mut self, ctx: &Context, action: Action) {
        match action {
            Action::Go(view) => {
                self.view = view;
                self.preview_open = false;
            }
            Action::CompilePlan => {
                self.resolve();
                self.view = View::Home;
                self.preview_open = true;
            }
            Action::VerifyDryRun => {
                self.view = View::Home;
                self.preview_open = true;
                self.live_armed = false;
                self.run_plan(ctx);
            }
            Action::RunBenchmark => {
                self.view = View::Telemetry;
                self.start_benchmark(ctx);
            }
            Action::NextTheme => self.set_theme(ctx, self.theme.next()),
            Action::SetTheme(id) => self.set_theme(ctx, id),
            Action::SetPath(path) => {
                self.path = path;
                self.resolve();
                self.view = View::Home;
                self.preview_open = false;
            }
            Action::OpenRule(id) => self.open_rule(&id),
            Action::OpenMyth(id) => {
                self.view = View::System;
                self.section = 1;
                self.myth_open = Some(id);
            }
            Action::RevertDryRun => {
                self.view = View::Ledger;
                self.run_revert(ctx, true);
            }
            Action::ToggleFullscreen => {
                let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
            }
            Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Frame
    // -----------------------------------------------------------------------------------------

    fn follow_skin_file(&mut self, ctx: &Context) {
        if self.theme_pinned {
            return;
        }
        let now = ctx.input(|i| i.time);
        if now - self.skin_file_checked_at < 1.0 {
            return;
        }
        self.skin_file_checked_at = now;
        let seen = skin_file_mtime();
        if seen != self.skin_file_seen {
            self.skin_file_seen = seen;
            if let Ok(p) = stratum_theme::resolve(None) {
                self.theme = p.id;
                self.skin.set(ctx, p);
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }

    fn drain_background(&mut self, ctx: &Context) {
        self.sampler
            .active
            .store(self.view == View::Telemetry, Ordering::Relaxed);
        while let Ok(sample) = self.sampler.rx.try_recv() {
            self.samples.push(sample);
            if self.samples.len() > 72 {
                self.samples.remove(0);
            }
            if self.scrub_follow {
                self.scrub = self.samples.len() - 1;
            }
        }
        if let Some(rx) = &self.bench_rx
            && let Ok(report) = rx.try_recv()
        {
            self.bench = Some(report);
            self.bench_rx = None;
        }
        if let Some(rx) = &self.probe_rx
            && let Ok(res) = rx.try_recv()
        {
            self.probe_rx = None;
            match res {
                Ok(report) => {
                    let dpcs = report.dpc_stats.len();
                    let isrs = report.isr_stats.len();
                    self.data.capture = report;
                    self.data.capture_is_live = true;
                    self.resolve();
                    self.say(
                        ctx,
                        format!("Live ETW probe complete: {dpcs} DPC modules, {isrs} ISR modules."),
                    );
                }
                Err(err) => {
                    self.say(ctx, format!("Live ETW probe: {err}"));
                }
            }
        }
    }

    fn keys(&mut self, ctx: &Context) {
        let open_palette = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K));
        if open_palette {
            self.toggle_palette();
            return;
        }
        if self.pal.open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if ctx.wants_keyboard_input() {
                ctx.memory_mut(|m| m.request_focus(egui::Id::NULL));
            } else if self.preview_open {
                self.preview_open = false;
            } else if self.view != View::Home {
                self.view = View::Home;
            }
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F2)) {
            self.set_theme(ctx, self.theme.next());
        }
        if ctx.input(|i| i.key_pressed(Key::F11)) {
            self.act(ctx, Action::ToggleFullscreen);
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        let pressed = |key: Key| ctx.input(|i| i.modifiers.is_none() && i.key_pressed(key));
        if pressed(Key::Slash) {
            self.toggle_palette();
            return;
        }
        for (key, view) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5]
            .into_iter()
            .zip(View::ALL)
        {
            if pressed(key) {
                self.view = view;
                self.preview_open = false;
            }
        }
    }

    fn toggle_palette(&mut self) {
        self.pal.open = !self.pal.open;
        if self.pal.open {
            self.pal.query.clear();
            self.pal.chip = 0;
            self.pal.cursor = 0;
            self.pal.focus_pending = true;
        }
    }

    /// The colour of the canvas light: the accent at rest, danger while LIVE is armed.
    fn state_light(&self) -> Rgb {
        if self.live_armed {
            self.skin.p.danger
        } else {
            self.skin.p.accent
        }
    }

    fn top_bar(&mut self, ctx: &Context) {
        let skin = self.skin.clone();
        egui::TopBottomPanel::top("top-bar")
            .exact_height(56.0)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(ca(skin.p.surface, 0.9))
                    .inner_margin(Margin::symmetric(24, 0)),
            )
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                ui.painter().hline(
                    bar.expand2(Vec2::new(24.0, 0.0)).x_range(),
                    bar.bottom(),
                    skin.hairline(),
                );
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("STRATUM")
                            .font(sans(15.0))
                            .extra_letter_spacing(3.5)
                            .strong()
                            .color(skin.ink()),
                    );
                    ui.add_space(18.0);
                    for (i, view) in View::ALL.into_iter().enumerate() {
                        if nav_tab(ui, &skin, i + 1, view.label(), self.view == view).clicked() {
                            self.view = view;
                            self.preview_open = false;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let labels: Vec<&str> = ThemeId::ALL.iter().map(|t| t.label()).collect();
                        let mut pick = ThemeId::ALL
                            .iter()
                            .position(|t| *t == self.theme)
                            .unwrap_or(0);
                        if widgets::segmented(
                            ui,
                            &skin,
                            egui::Id::new("direction"),
                            &labels,
                            &mut pick,
                        ) {
                            self.set_theme(ctx, ThemeId::ALL[pick]);
                        }
                        ui.add_space(6.0);
                        if self.live_armed {
                            widgets::state_word(
                                ui,
                                "LIVE",
                                c(skin.p.background),
                                c(skin.p.danger),
                                c(skin.p.danger),
                            );
                        } else {
                            widgets::state_word(
                                ui,
                                "DRY-RUN",
                                c(skin.p.safe),
                                Color32::TRANSPARENT,
                                c(skin.p.safe),
                            );
                        }
                        ui.add_space(6.0);
                        let target = self.target_line();
                        let width = ui
                            .painter()
                            .layout_no_wrap(target.clone(), mono(12.5), skin.ink2())
                            .size()
                            .x;
                        if ui.available_width() > width + 16.0 {
                            ui.label(RichText::new(target).font(mono(12.5)).color(skin.ink2()));
                        }
                    });
                });
            });
    }

    /// `COHENPC  i9-13900K  RTX 4060 Ti`
    pub fn target_line(&self) -> String {
        let fp = &self.data.fp;
        let gpu = fp
            .gpus
            .first()
            .map(|g| short_gpu(&g.name))
            .unwrap_or_default();
        format!("{}  {}  {}", fp.hostname, short_cpu(&fp.cpu.brand), gpu)
    }

    fn hint_bar(&mut self, ctx: &Context) {
        let skin = self.skin.clone();
        let now = ctx.input(|i| i.time);
        if self.toast.as_ref().is_some_and(|(_, at)| now - at > 6.0) {
            self.toast = None;
        }
        egui::TopBottomPanel::bottom("hint-bar")
            .exact_height(38.0)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(ca(skin.p.surface, 0.9))
                    .inner_margin(Margin::symmetric(24, 0)),
            )
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                ui.painter().hline(
                    bar.expand2(Vec2::new(24.0, 0.0)).x_range(),
                    bar.top(),
                    skin.hairline(),
                );
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let command_key = if cfg!(target_os = "macos") {
                        "Cmd+K"
                    } else {
                        "Ctrl+K"
                    };
                    let hints = [
                        ("Enter", "Select"),
                        ("Esc", "Back"),
                        (command_key, "Command"),
                        ("F2", "Theme"),
                        ("1-5", "Views"),
                    ];
                    for (i, (key, what)) in hints.into_iter().enumerate() {
                        if i > 0 {
                            ui.label(
                                RichText::new("\u{00B7}")
                                    .font(sans(13.0))
                                    .color(skin.ink2()),
                            );
                        }
                        ui.label(RichText::new(key).font(mono(12.5)).color(skin.ink()));
                        ui.label(RichText::new(what).font(sans(13.0)).color(skin.ink2()));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let status = match &self.toast {
                            Some((text, _)) => text.clone(),
                            None if self.data.fp_is_live => "Reading this machine".to_string(),
                            None => format!("Reference data from {}", self.data.fp.hostname),
                        };
                        ui.label(RichText::new(status).font(sans(13.0)).color(skin.ink2()));
                    });
                });
            });
        if self.toast.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    fn central(&mut self, ctx: &Context) {
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                let full = ui.max_rect();
                // Home is one calm column; the working views get the full measure.
                let measure = if self.view == View::Home && !self.preview_open {
                    720.0
                } else {
                    1120.0
                };
                let width = (full.width() - 64.0).min(measure);
                let column = Rect::from_min_size(
                    Pos2::new(full.center().x - width / 2.0, full.top()),
                    Vec2::new(width, full.height()),
                );
                ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(self.view.label())
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_space(36.0);
                            match self.view {
                                View::Home => self.view_home(ui),
                                View::Telemetry => self.view_telemetry(ui),
                                View::Matrix => self.view_matrix(ui),
                                View::Ledger => self.view_ledger(ui),
                                View::System => self.view_system(ui),
                            }
                            ui.add_space(36.0);
                        });
                });
            });
    }

    // -----------------------------------------------------------------------------------------
    // Command palette
    // -----------------------------------------------------------------------------------------

    fn palette_overlay(&mut self, ctx: &Context) {
        if !self.pal.open {
            return;
        }
        let skin = self.skin.clone();
        let screen = ctx.screen_rect();
        // Scrim: the canvas dims, the palette is the only lit thing.
        let scrim = egui::Area::new(egui::Id::new("palette-scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    rect,
                    0.0,
                    ca(skin.p.background.mix(Rgb(0, 0, 0), 0.6), 0.6),
                );
                response
            });
        if scrim.inner.clicked() {
            self.pal.open = false;
            return;
        }

        let (prefix, _) = palette::parse_query(&self.pal.query);
        let chip = prefix.unwrap_or(Scope::ALL[self.pal.chip]);
        let hits = palette::search(&self.pal_items, Scope::ALL[self.pal.chip], &self.pal.query);
        self.pal.cursor = self.pal.cursor.min(hits.len().saturating_sub(1));

        let (up, down, enter, escape, tab) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
                i.consume_key(Modifiers::NONE, Key::Tab),
            )
        });
        let moved = up || down;
        if up {
            self.pal.cursor = self.pal.cursor.saturating_sub(1);
        }
        if down && self.pal.cursor + 1 < hits.len() {
            self.pal.cursor += 1;
        }
        if tab {
            self.pal.chip = (self.pal.chip + 1) % Scope::ALL.len();
            self.pal.cursor = 0;
        }
        if escape {
            self.pal.open = false;
            return;
        }

        let width = (screen.width() - 48.0).min(680.0);
        let mut chosen: Option<Action> = enter
            .then(|| {
                hits.get(self.pal.cursor)
                    .map(|i| self.pal_items[*i].action.clone())
            })
            .flatten();
        egui::Area::new(egui::Id::new("palette"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, (screen.height() * 0.14).max(72.0)))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(c(skin.p.surface))
                    .stroke(skin.hairline())
                    .corner_radius(16)
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(width - 28.0);
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.pal.query)
                                .hint_text(
                                    RichText::new("Search rules, myths and commands")
                                        .color(skin.ink2()),
                                )
                                .font(sans(18.0))
                                .frame(false)
                                .desired_width(f32::INFINITY),
                        );
                        if self.pal.focus_pending {
                            edit.request_focus();
                            self.pal.focus_pending = false;
                        }
                        if edit.changed() {
                            self.pal.cursor = 0;
                        }
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for (i, scope) in Scope::ALL.into_iter().enumerate() {
                                if widgets::chip(ui, &skin, scope.label(), scope == chip).clicked() {
                                    self.pal.chip = i;
                                    self.pal.cursor = 0;
                                    // A chip replaces whatever prefix was typed.
                                    let (_, text) = palette::parse_query(&self.pal.query);
                                    self.pal.query = text.to_string();
                                    edit.request_focus();
                                }
                            }
                        });
                        let top = ui.cursor().top();
                        ui.painter().hline(ui.max_rect().x_range(), top, skin.hairline());
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical()
                            .id_salt("palette-rows")
                            .max_height((screen.height() * 0.5).max(180.0))
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                if hits.is_empty() {
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new("Nothing matches. Try a rule id, a driver name, or / for commands.")
                                            .font(sans(14.0))
                                            .color(skin.ink2()),
                                    );
                                    ui.add_space(10.0);
                                }
                                for (row, index) in hits.iter().enumerate() {
                                    let item = &self.pal_items[*index];
                                    let response = palette_row(ui, &skin, item, row == self.pal.cursor);
                                    if row == self.pal.cursor && moved {
                                        response.scroll_to_me(None);
                                    }
                                    if response.clicked() {
                                        chosen = Some(item.action.clone());
                                    }
                                }
                            });
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "{} results   Up and Down to move, Enter to run, Tab for the next scope, Esc to close",
                                hits.len()
                            ))
                            .font(sans(12.5))
                            .color(skin.ink2()),
                        );
                    });
            });
        if let Some(action) = chosen {
            self.pal.open = false;
            self.act(ctx, action);
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let bg = self.skin.p.background;
        [
            f32::from(bg.0) / 255.0,
            f32::from(bg.1) / 255.0,
            f32::from(bg.2) / 255.0,
            1.0,
        ]
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if let Some(mut capture) = self.capture.take() {
            capture.drive(self, ctx);
            self.capture = Some(capture);
        }
        self.follow_skin_file(ctx);
        self.drain_background(ctx);
        self.keys(ctx);
        self.skin.paint_canvas(ctx, self.state_light());
        self.top_bar(ctx);
        self.hint_bar(ctx);
        self.central(ctx);
        self.palette_overlay(ctx);
    }
}

fn skin_file_mtime() -> Option<SystemTime> {
    stratum_theme::config_path()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
}

fn empty_plan(data: &Data) -> ResolvedPlan {
    ResolvedPlan {
        path: OptimizationPath::NewPgos,
        fingerprint_hostname: data.fp.hostname.clone(),
        ordered_rule_ids: Vec::new(),
        blocked_rules: Vec::new(),
        findings: Vec::new(),
        requires_reboot: false,
        cbs_servicing_intact: true,
        mandatory_backups_required: Vec::new(),
    }
}

/// A view tab in the top bar: its number key, its name, and a light under the open one.
fn nav_tab(ui: &mut Ui, skin: &Skin, key: usize, label: &str, active: bool) -> egui::Response {
    let key_text = key.to_string();
    let key_galley = ui
        .painter()
        .layout_no_wrap(key_text, mono(12.0), skin.ink2());
    let color = if active { skin.ink() } else { skin.ink2() };
    let label_galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), sans(14.5), color);
    let size = Vec2::new(key_galley.size().x + label_galley.size().x + 30.0, 56.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered() || active, 0.12);
    let mut x = rect.left() + 12.0;
    painter.galley(
        Pos2::new(x, rect.center().y - key_galley.size().y / 2.0 + 0.5),
        key_galley.clone(),
        skin.ink2(),
    );
    x += key_galley.size().x + 6.0;
    let ink = skin.p.ink_secondary.mix(skin.p.ink_primary, hover);
    painter.text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        sans(14.5),
        c(ink),
    );
    if active {
        painter.hline(
            rect.shrink2(Vec2::new(12.0, 0.0)).x_range(),
            rect.bottom() - 1.0,
            line(2.0, skin.hot()),
        );
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink2(Vec2::new(4.0, 12.0)),
            6.0,
            line(1.5, skin.hot()),
            StrokeKind::Outside,
        );
    }
    response
}

fn palette_row(ui: &mut Ui, skin: &Skin, item: &Item, selected: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 46.0), Sense::click());
    let painter = ui.painter();
    if selected || response.hovered() {
        let alpha = if selected { 1.0 } else { 0.5 };
        painter.rect_filled(rect, 8.0, ca(skin.p.elevated, alpha));
    }
    // On the lit row every word is primary ink, the only ink promised on `elevated`.
    let (ink, ink2) = if selected {
        (skin.ink(), skin.ink())
    } else {
        (skin.ink(), skin.ink2())
    };
    let kind = match item.kind {
        palette::Kind::Command => "command",
        palette::Kind::Rule => "rule",
        palette::Kind::Myth => "myth",
        palette::Kind::PathOrTheme => "setting",
        palette::Kind::Ledger => "ledger",
    };
    let hint = painter.layout_no_wrap(item.hint.clone(), mono(12.5), ink2);
    let hint_w = hint.size().x + 18.0;
    let key = Rect::from_center_size(
        Pos2::new(rect.right() - 12.0 - hint_w / 2.0, rect.center().y),
        Vec2::new(hint_w, 24.0),
    );
    painter.rect_stroke(key, 6.0, line(1.0, c(skin.p.hairline)), StrokeKind::Inside);
    painter.galley(key.center() - hint.size() / 2.0, hint, ink2);

    let text_clip = Rect::from_min_max(rect.min, Pos2::new(key.left() - 12.0, rect.bottom()));
    let clipped = painter.with_clip_rect(text_clip);
    let left = rect.left() + 12.0;
    if let Some(tier) = item.tier {
        let color = c(stratum_theme::labels::tier_color(&skin.p, tier));
        clipped.circle_filled(Pos2::new(left + 4.0, rect.center().y - 9.0), 3.5, color);
    }
    let title_x = if item.tier.is_some() {
        left + 16.0
    } else {
        left
    };
    clipped.text(
        Pos2::new(title_x, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        &item.title,
        sans(15.0),
        ink,
    );
    clipped.text(
        Pos2::new(left, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        format!("{kind}  {}", item.detail),
        mono(12.0),
        ink2,
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_map_to_keys_one_to_five() {
        assert_eq!(View::ALL.len(), 5);
        assert_eq!(View::ALL[1].label(), "Telemetry");
        assert_eq!(TIERS.map(RiskTier::code), [1, 2, 3, 4]);
    }
}
