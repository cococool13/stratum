//! The window: what it knows, what it is doing, and which screen is showing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

use eframe::egui::{self, Align, Context, Frame, Key, Layout, Margin, Sense, Ui, Vec2};
use stratum_core::catalog::{Goal, Takes};
use stratum_core::drivers::Driver;
use stratum_core::trial::Trial;
use stratum_core::{Item, REAL, State};
use stratum_theme::ThemeId;

use crate::capture::Capture;
use crate::image::Form;
use crate::skin::{Skin, c, display};
use crate::widgets::{body, headline, note, paragraph, quiet_button, tab};
use crate::worker::{self, Job, Look, News};
use crate::{drivers, history, image, tune};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Tune,
    Drivers,
    Image,
    History,
}

const TABS: [(View, &str, Key); 4] = [
    (View::Tune, "Tune", Key::Num1),
    (View::Drivers, "Drivers", Key::Num2),
    (View::Image, "Custom Windows", Key::Num3),
    (View::History, "History", Key::Num4),
];

/// A job that is running, and how far along it is.
pub struct Busy {
    pub view: View,
    /// The rule being tested, if this is a test.
    pub rule: Option<String>,
    pub done: f32,
    pub text: String,
}

pub struct Notice {
    pub text: String,
    pub bad: bool,
    /// What to switch back on and off to undo it.
    pub undo: Option<(Vec<String>, Vec<String>)>,
}

pub struct App {
    pub skin: Skin,
    pub view: View,
    pub look: Option<Box<Look>>,
    pub busy: Option<Busy>,
    pub notice: Option<Notice>,
    /// Switches that differ from what Stratum suggests.
    pub choice: BTreeMap<String, bool>,
    pub open: Option<Goal>,
    pub picked: Option<String>,
    pub game: String,
    pub tests: BTreeMap<String, Result<Trial, String>>,
    pub found: Option<Result<Vec<Driver>, String>>,
    pub form: Form,
    broken: Option<String>,
    last: (Vec<String>, Vec<String>),
    jobs: Sender<Job>,
    news: Receiver<News>,
    capture: Option<Capture>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, capture: Option<PathBuf>) -> Self {
        let palette = stratum_theme::resolve(None).unwrap_or_else(|_| ThemeId::default().palette());
        let (jobs, news) = worker::start(cc.egui_ctx.clone());
        Self {
            skin: Skin::new(&cc.egui_ctx, palette),
            view: View::Tune,
            look: None,
            busy: None,
            notice: None,
            choice: BTreeMap::new(),
            open: None,
            picked: None,
            game: String::new(),
            tests: BTreeMap::new(),
            found: None,
            form: Form::default(),
            broken: None,
            last: Default::default(),
            jobs,
            news,
            capture: capture.map(Capture::new),
        }
    }

    pub fn set_theme(&mut self, ctx: &Context, id: ThemeId) {
        self.skin.set(ctx, id.palette());
    }

    pub fn send(&mut self, job: Job) {
        if self.busy.is_some() {
            return;
        }
        let rule = if let Job::Test { rule, .. } = &job { Some(rule.clone()) } else { None };
        if let Job::Change { on, off } = &job {
            self.last = (on.clone(), off.clone());
            self.notice = None;
        }
        self.busy = Some(Busy { view: self.view, rule, done: 0.0, text: String::new() });
        if self.jobs.send(job).is_err() {
            self.busy = None;
            self.broken = Some("Stratum stopped working. Close it and open it again".into());
        }
    }

    fn hear(&mut self) {
        while let Ok(news) = self.news.try_recv() {
            match news {
                News::Look(look) => self.look = Some(look),
                News::Step(done, text) => {
                    if let Some(b) = &mut self.busy {
                        (b.done, b.text) = (done, text);
                    }
                }
                News::Changed { failed } => self.changed(&failed),
                News::Tested(result) => {
                    if let Some(rule) = self.busy.as_ref().and_then(|b| b.rule.clone()) {
                        // The test already left the rule the way it should be.
                        self.choice.insert(
                            rule.clone(),
                            matches!(&result, Ok(t) if t.answer == stratum_core::trial::Answer::Better),
                        );
                        self.tests.insert(rule, result);
                    }
                }
                News::Drivers(found) => self.found = Some(found),
                News::Iso(path) => {
                    if let Some(path) = path {
                        self.form.iso = path.display().to_string();
                    }
                }
                News::Image(result) => self.form.result = Some(result),
                News::Broken(why) => self.broken = Some(why),
                News::Idle => self.busy = None,
            }
        }
    }

    fn changed(&mut self, failed: &[(String, String)]) {
        let (on, off) = std::mem::take(&mut self.last);
        for r in on.iter().chain(&off) {
            self.choice.remove(r);
        }
        // Remember what was switched off, or the suggestion would switch it back on.
        self.choice.extend(off.iter().map(|r| (r.clone(), false)));
        let ok = |r: &&String| !failed.iter().any(|(f, _)| f == *r);
        let takes = on.iter().chain(&off).filter(ok).filter_map(|r| stratum_core::catalog::rule(r)).map(|r| r.takes);
        let finish = match takes.max() {
            Some(Takes::Restart) => "Restart your PC to finish.",
            Some(Takes::SignIn) => "Sign out and back in to finish.",
            Some(Takes::Relaunch) => "Reopen your games to finish.",
            _ => "",
        };
        let undo = (off.iter().filter(ok).cloned().collect(), on.iter().filter(ok).cloned().collect::<Vec<_>>());
        self.notice = Some(match failed.first() {
            None => Notice { text: format!("Done. {finish}").trim().into(), bad: false, undo: Some(undo) },
            Some((rule, why)) => {
                let name = stratum_core::catalog::rule(rule).map_or(rule.as_str(), |r| r.title.as_str());
                let more = if failed.len() > 1 { format!(" {} more failed too.", failed.len() - 1) } else { String::new() };
                Notice { text: format!("Couldn't change “{name}”. {why}.{more}"), bad: true, undo: Some(undo) }
            }
        });
    }

    /// Rules Stratum has switched on and can switch off again.
    pub fn owned(&self) -> BTreeSet<&str> {
        self.look.iter().flat_map(|l| l.ledger.active()).map(|(_, e)| e.rule.as_str()).collect()
    }

    /// Whether the PC already works the way this rule wants.
    pub fn is_on(item: &Item) -> bool {
        item.state == State::Set
    }

    /// Whether the switch shows on. Until someone touches it, it follows Stratum's advice.
    pub fn wants(&self, item: &Item, owned: &BTreeSet<&str>) -> bool {
        let id = item.rule.id.as_str();
        match self.choice.get(id) {
            Some(want) => *want,
            None => Self::is_on(item) || (item.ready() && (item.rule.recommended || owned.contains(id))),
        }
    }

    /// What Apply would switch on and off.
    pub fn pending(&self) -> (Vec<String>, Vec<String>) {
        let owned = self.owned();
        let (mut on, mut off) = (Vec::new(), Vec::new());
        for item in self.look.iter().flat_map(|l| &l.plan.items) {
            let id = item.rule.id.as_str();
            match self.wants(item, &owned) {
                true if item.ready() => on.push(id.into()),
                false if owned.contains(id) => off.push(id.into()),
                _ => {}
            }
        }
        (on, off)
    }

    /// Every rule whose switch shows on, for building an image.
    pub fn chosen(&self) -> Vec<String> {
        let owned = self.owned();
        let items = self.look.iter().flat_map(|l| &l.plan.items);
        items
            .filter(|i| self.wants(i, &owned) && !matches!(i.state, State::No { .. }))
            .map(|i| i.rule.id.clone())
            .collect()
    }

    fn keys(&mut self, ctx: &Context) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F2)) {
            self.next_theme(ctx);
        }
        if ctx.memory(|m| m.focused()).is_some() {
            return;
        }
        for (view, _, key) in TABS {
            if ctx.input(|i| i.key_pressed(key)) {
                self.view = view;
            }
        }
    }

    fn next_theme(&mut self, ctx: &Context) {
        let next = self.skin.p.id.next();
        self.set_theme(ctx, next);
        // Colours are a nicety. If they can't be saved, they still changed for now.
        let _ = stratum_theme::set_theme(next);
    }

    fn top_bar(&mut self, ctx: &Context) {
        let frame = Frame::new().inner_margin(Margin { left: 40, right: 32, top: 16, bottom: 12 });
        egui::TopBottomPanel::top("top").frame(frame).show_separator_line(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Stratum").font(display(19.0)).color(self.skin.ink()));
                ui.add_space(20.0);
                for (view, name, _) in TABS {
                    if tab(ui, &self.skin, name, self.view == view).clicked() {
                        self.view = view;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (rect, dot) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    dot.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Change colors"));
                    ui.painter().circle_filled(rect.center(), 8.0, c(self.skin.p.accent));
                    ui.painter().circle_stroke(rect.center(), 8.0, crate::skin::line(1.5, self.skin.ink2()));
                    if dot.on_hover_text("Change colors (F2)").clicked() {
                        self.next_theme(ctx);
                    }
                    if !REAL {
                        ui.add_space(8.0);
                        note(ui, &self.skin, "Example PC");
                    }
                });
            });
        });
    }

    /// The result of the last change, with its undo.
    pub fn show_notice(&mut self, ui: &mut Ui) {
        let Some(n) = &self.notice else { return };
        let color = c(if n.bad { self.skin.p.danger } else { self.skin.p.safe });
        paragraph(ui, &n.text, color);
        if let Some((on, off)) = n.undo.clone().filter(|(on, off)| !on.is_empty() || !off.is_empty())
            && quiet_button(ui, &self.skin, "Undo").clicked()
        {
            self.send(Job::Change { on, off });
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.hear();
        if let Some(mut cap) = self.capture.take() {
            cap.drive(self, ctx);
            self.capture = Some(cap);
        }
        self.keys(ctx);
        self.skin.paint_canvas(ctx, self.skin.p.accent);
        self.top_bar(ctx);
        let frame = Frame::new().inner_margin(Margin { left: 40, right: 40, top: 20, bottom: 0 });
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if let Some(why) = &self.broken {
                headline(ui, &self.skin, "Stratum can't read this PC");
                body(ui, &self.skin, why);
                return;
            }
            if self.look.is_none() {
                headline(ui, &self.skin, "Looking at your PC…");
                return;
            }
            if self.view == View::Tune {
                return tune::show(self, ui);
            }
            // The other screens are one column, kept narrow enough to read across.
            let mut rect = ui.available_rect_before_wrap();
            rect.set_width(rect.width().min(800.0));
            let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(self.view as u8));
            match self.view {
                View::Drivers => drivers::show(self, ui),
                View::Image => image::show(self, ui),
                _ => history::show(self, ui),
            }
        });
    }
}
