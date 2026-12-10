//! Telemetry: the instrument drill-down. One dot-matrix figure, a scrubbable live trace, and
//! the driver and core breakdowns behind it.

use eframe::egui::{self, Id, Pos2, Rect, RichText, StrokeKind, Ui, UiBuilder, Vec2};
use stratum_theme::Rgb;
use stratum_theme::labels::group_thousands;
use stratum_types::{CpuTopologyClass, FindingSeverity};

use crate::app::App;
use crate::home::{heading, note};
use crate::skin::{c, ca, line, mono, sans};
use crate::widgets;

struct Metric {
    value: f64,
    decimals: usize,
    unit: &'static str,
    label: String,
    source: String,
    /// True when this figure is the subject of an active finding; it then glows in the alarm colour.
    alarm: bool,
}

/// `0-15` for a contiguous run of ids, else a count.
fn id_range(ids: &[u32]) -> String {
    match (ids.first(), ids.last()) {
        (Some(a), Some(b)) if (*b - *a) as usize + 1 == ids.len() => format!("CPU Sets {a}-{b}"),
        _ => format!("{} CPU Sets", ids.len()),
    }
}

impl App {
    fn metric(&self, index: usize) -> Metric {
        let local = self.bench.as_ref();
        let bench = local.unwrap_or(&self.data.reference_bench);
        let bench_source = if local.is_some() {
            "Measured on this machine, quick run".to_string()
        } else {
            format!("{} reference benchmark", self.data.capture_host())
        };
        match index {
            0 => match bench.timer_jitter.os_timer_resolution_us {
                Some(resolution) => Metric {
                    value: resolution,
                    decimals: 1,
                    unit: "\u{00B5}s",
                    label: "Kernel timer resolution".into(),
                    source: bench_source,
                    alarm: false,
                },
                None => Metric {
                    value: bench.timer_jitter.mean_us,
                    decimals: 1,
                    unit: "\u{00B5}s",
                    label: "Actual length of a 1 ms sleep, mean".into(),
                    source: bench_source,
                    alarm: false,
                },
            },
            1 => {
                let capture = &self.data.capture;
                let top = capture.dpc_stats.first();
                let seconds = u64::from(capture.duration_seconds.max(1));
                Metric {
                    value: top.map_or(0.0, |d| (d.count / seconds) as f64),
                    decimals: 0,
                    unit: "DPC/s",
                    label: format!(
                        "{} DPC rate",
                        top.map_or("No driver", |d| d.module_name.as_str())
                    ),
                    source: if self.data.capture_is_live {
                        format!(
                            "Measured live on {}, {} s",
                            self.data.capture_host(),
                            capture.duration_seconds
                        )
                    } else {
                        format!(
                            "{} reference capture, {} s",
                            self.data.capture_host(),
                            capture.duration_seconds
                        )
                    },
                    alarm: self.plan.findings.iter().any(|f| f.code.contains("DPC")),
                }
            }
            _ => Metric {
                value: bench.memory_latency.ns_per_hop,
                decimals: 2,
                unit: "ns/hop",
                label: format!(
                    "DRAM latency, {} MiB random walk",
                    bench.memory_latency.working_set_mb
                ),
                source: bench_source,
                alarm: false,
            },
        }
    }

    pub(crate) fn view_telemetry(&mut self, ui: &mut Ui) {
        match widgets::column_rects(ui, 0.52, 48.0, 860.0) {
            Some((left, right)) => {
                let a = ui
                    .scope_builder(UiBuilder::new().max_rect(left), |ui| {
                        self.telemetry_instrument(ui)
                    })
                    .response
                    .rect;
                let b = ui
                    .scope_builder(UiBuilder::new().max_rect(right), |ui| {
                        self.telemetry_breakdown(ui)
                    })
                    .response
                    .rect;
                ui.advance_cursor_after_rect(a.union(b));
            }
            None => {
                self.telemetry_instrument(ui);
                ui.add_space(28.0);
                self.telemetry_breakdown(ui);
            }
        }
    }

    fn telemetry_instrument(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let p = skin.p;
        let ctx = ui.ctx().clone();

        let labels = ["Kernel timer", "DPC rate", "DRAM latency"];
        widgets::segmented(ui, &skin, Id::new("metric"), &labels, &mut self.metric);
        ui.add_space(14.0);
        let metric = self.metric(self.metric);

        // The instrument: a bezel on the canvas with a screen set into it. An object, not a card.
        let width = ui.available_width();
        let (bezel, _) = ui.allocate_exact_size(Vec2::new(width, 176.0), egui::Sense::hover());
        let screen = bezel.shrink(10.0);
        let screen_fill = if p.dark {
            p.background.mix(Rgb(0, 0, 0), 0.45)
        } else {
            p.elevated
        };
        let painter = ui.painter().clone();
        painter.rect_filled(bezel, 24.0, ca(p.surface, 0.9));
        painter.rect_stroke(bezel, 24.0, skin.hairline(), StrokeKind::Inside);
        painter.rect_filled(screen, 14.0, c(screen_fill));
        skin.paint_scanlines(&painter, screen.shrink(5.0), 0.7);
        painter.rect_stroke(
            screen,
            14.0,
            line(1.0, ca(p.hairline, 0.6)),
            StrokeKind::Inside,
        );

        let shown =
            f64::from(ctx.animate_value_with_time(Id::new("readout"), metric.value as f32, 0.55));
        // Snap at rest so the figure is exact, not the f32 the animation passed through.
        let shown = if (shown - metric.value).abs() < 0.5 * 10f64.powi(-(metric.decimals as i32)) {
            metric.value
        } else {
            shown
        };
        let text = widgets::format_reading(shown, metric.decimals);
        let lit = if metric.alarm {
            p.danger
        } else {
            p.ink_primary
        };
        let inner = screen.shrink2(Vec2::new(26.0, 0.0));
        let unit_galley = painter.layout_no_wrap(metric.unit.to_string(), sans(16.0), skin.ink2());
        let pitch = ((inner.width() - unit_galley.size().x - 14.0) / 34.0).clamp(5.0, 13.0);
        let dots_h = pitch * 7.0;
        let dots_origin = Pos2::new(inner.left(), screen.center().y - dots_h / 2.0);
        let dots = ui
            .scope_builder(
                UiBuilder::new().max_rect(Rect::from_min_size(
                    dots_origin,
                    Vec2::new(inner.width(), dots_h),
                )),
                |ui| widgets::dot_readout(ui, &text, 6, 34, pitch, c(lit), ca(p.ink_primary, 0.07)),
            )
            .response
            .rect;
        painter.galley(
            Pos2::new(
                dots.right() + 14.0,
                dots.bottom() - unit_galley.size().y + 2.0,
            ),
            unit_galley,
            skin.ink2(),
        );
        ui.advance_cursor_after_rect(bezel);

        ui.add_space(12.0);
        ui.label(
            RichText::new(&metric.label)
                .font(sans(16.0))
                .color(skin.ink()),
        );
        ui.label(
            RichText::new(&metric.source)
                .font(sans(14.0))
                .color(skin.ink2()),
        );
        ui.add_space(30.0);

        heading(ui, &skin, "Scheduler wakeup, live");
        if self.samples.is_empty() {
            note(ui, &skin, "Sampling this machine.");
            ui.add_space(96.0);
        } else {
            let values: Vec<f32> = self.samples.iter().map(|s| s.wake_p99_us as f32).collect();
            let response = widgets::scrub_bars(ui, &skin, &values, &mut self.scrub, 96.0);
            self.scrub_follow = !response.hovered() && !response.has_focus();
            let pick = self.scrub.min(self.samples.len() - 1);
            let sample = self.samples[pick];
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "Sample {} of {}    p50 {:.2} \u{00B5}s    p99 {:.2} \u{00B5}s",
                    pick + 1,
                    self.samples.len(),
                    sample.wake_p50_us,
                    sample.wake_p99_us
                ))
                .font(mono(13.0))
                .color(skin.ink()),
            );
            note(
                ui,
                &skin,
                "Measured on this machine every 0.6 s. Hover to scrub.",
            );
        }
        ui.add_space(22.0);
        ui.horizontal_wrapped(|ui| {
            if self.benchmark_running() {
                note(ui, &skin, "Benchmark running on this machine.");
            } else if widgets::quiet_button(ui, &skin, "Run Benchmark").clicked() {
                self.start_benchmark(&ctx);
            }
            if self.probe_running() {
                note(ui, &skin, "Recording 10 s live ETW trace...");
            } else if widgets::quiet_button(ui, &skin, "Run Live ETW Probe (10 s)").clicked() {
                self.start_live_probe(&ctx);
            }
        });
    }

    fn telemetry_breakdown(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let capture = &self.data.capture;
        let storm = self.plan.findings.iter().any(|f| f.code.contains("DPC"));

        heading(
            ui,
            &skin,
            &format!("DPC time by driver, {} s", capture.duration_seconds),
        );
        ui.add_space(4.0);
        let dpc_max = capture
            .dpc_stats
            .iter()
            .map(|d| d.total_ms)
            .fold(f64::MIN_POSITIVE, f64::max);
        let seconds = u64::from(capture.duration_seconds.max(1));
        for (i, stat) in capture.dpc_stats.iter().take(4).enumerate() {
            let color = if i == 0 && storm {
                c(skin.p.danger)
            } else {
                skin.hot()
            };
            widgets::bar_row(
                ui,
                &skin,
                &stat.module_name,
                &format!("{:.2} ms", stat.total_ms),
                (stat.total_ms / dpc_max) as f32,
                color,
            );
        }
        if let Some(top) = capture.dpc_stats.first() {
            note(
                ui,
                &skin,
                &format!(
                    "{} fired {} DPCs, {} per second.",
                    top.module_name,
                    group_thousands(top.count),
                    group_thousands(top.count / seconds)
                ),
            );
        }
        ui.add_space(24.0);

        heading(ui, &skin, "ISR time by driver");
        ui.add_space(4.0);
        let isr_max = capture
            .isr_stats
            .iter()
            .map(|d| d.total_ms)
            .fold(f64::MIN_POSITIVE, f64::max);
        for stat in capture.isr_stats.iter().take(3) {
            widgets::bar_row(
                ui,
                &skin,
                &stat.module_name,
                &format!("{:.2} ms", stat.total_ms),
                (stat.total_ms / isr_max) as f32,
                skin.hot(),
            );
        }
        ui.add_space(24.0);

        heading(ui, &skin, "CPU Sets");
        ui.add_space(6.0);
        let session = stratum_session::build_session_isolation_plan(&self.data.fp);
        let (game, background) = match self.data.fp.cpu.topology_class {
            CpuTopologyClass::IntelHybridPE => ("P-cores, games", "E-cores, background"),
            CpuTopologyClass::DualCcdX3d => ("V-Cache CCD, games", "Frequency CCD, background"),
            _ => ("Game threads", "Background"),
        };
        if session.game_cpu_set_ids.is_empty() && session.background_cpu_set_ids.is_empty() {
            widgets::cpu_lane(
                ui,
                &skin,
                "All cores",
                &format!("{} logical processors", self.data.fp.cpu.logical_processors),
                self.data.fp.cpu.logical_processors as usize,
                skin.hot(),
            );
        } else {
            widgets::cpu_lane(
                ui,
                &skin,
                game,
                &id_range(&session.game_cpu_set_ids),
                session.game_cpu_set_ids.len(),
                skin.hot(),
            );
            ui.add_space(4.0);
            widgets::cpu_lane(
                ui,
                &skin,
                background,
                &id_range(&session.background_cpu_set_ids),
                session.background_cpu_set_ids.len(),
                c(skin.p.ink_muted),
            );
        }
        ui.add_space(6.0);
        note(ui, &skin, &session.reason);

        if !self.plan.findings.is_empty() {
            ui.add_space(24.0);
            heading(ui, &skin, "Findings");
            ui.add_space(4.0);
            for finding in &self.plan.findings {
                let light = match finding.severity {
                    FindingSeverity::Critical => skin.p.danger,
                    FindingSeverity::Warning => skin.p.warning,
                    FindingSeverity::Info => skin.p.safe,
                };
                ui.horizontal_top(|ui| {
                    let (dot, _) =
                        ui.allocate_exact_size(Vec2::new(12.0, 20.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.0, c(light));
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&finding.title)
                                .font(sans(14.5))
                                .color(skin.ink()),
                        );
                        if let Some(action) = &finding.manual_action {
                            ui.label(RichText::new(action).font(sans(14.0)).color(skin.ink2()));
                        }
                    });
                });
                ui.add_space(6.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contiguous_cpu_sets_read_as_a_range() {
        let ids: Vec<u32> = (0..16).collect();
        assert_eq!(id_range(&ids), "CPU Sets 0-15");
        assert_eq!(id_range(&[0, 2, 4]), "3 CPU Sets");
        assert_eq!(id_range(&[]), "0 CPU Sets");
    }
}
