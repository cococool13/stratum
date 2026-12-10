//! Truecolor terminal ink for the guided output, driven by the shared skin.
//!
//! Every line is painted on the theme's own canvas (`ESC[K` fills to the right edge), so the
//! contrast the theme crate tests is the contrast you get, whatever the terminal's own colours.

use stratum_theme::{Rgb, ThemePalette};

pub struct Ink {
    pub p: ThemePalette,
    pub color: bool,
    /// Usable columns inside the one-column margins.
    pub width: usize,
}

impl Ink {
    fn sgr_fg(c: Rgb) -> String {
        format!("\x1b[38;2;{};{};{}m", c.0, c.1, c.2)
    }

    /// A coloured span that hands back to the primary ink.
    pub fn fg(&self, c: Rgb, s: &str) -> String {
        if self.color {
            format!("{}{s}{}", Self::sgr_fg(c), Self::sgr_fg(self.p.ink_primary))
        } else {
            s.to_string()
        }
    }

    pub fn bold(&self, s: &str) -> String {
        if self.color {
            format!("\x1b[1m{s}\x1b[22m")
        } else {
            s.to_string()
        }
    }

    pub fn secondary(&self, s: &str) -> String {
        self.fg(self.p.ink_secondary, s)
    }

    pub fn muted(&self, s: &str) -> String {
        self.fg(self.p.ink_muted, s)
    }

    pub fn hot(&self, s: &str) -> String {
        self.fg(self.p.accent_hot, s)
    }

    /// A filled colour swatch of `cells` columns.
    pub fn swatch(&self, c: Rgb, cells: usize) -> String {
        if self.color {
            format!(
                "\x1b[48;2;{};{};{}m{}\x1b[48;2;{};{};{}m",
                c.0,
                c.1,
                c.2,
                " ".repeat(cells),
                self.p.background.0,
                self.p.background.1,
                self.p.background.2
            )
        } else {
            "#".repeat(cells)
        }
    }

    /// One canvas line, newline included.
    pub fn line(&self, content: &str) -> String {
        if self.color {
            let bg = self.p.background;
            format!(
                "\x1b[48;2;{};{};{}m{} {content}\x1b[K\x1b[0m\n",
                bg.0,
                bg.1,
                bg.2,
                Self::sgr_fg(self.p.ink_primary)
            )
        } else {
            format!(" {content}").trim_end().to_string() + "\n"
        }
    }
}

/// A buffer of canvas lines.
pub struct Page<'a> {
    pub ink: &'a Ink,
    out: String,
}

impl<'a> Page<'a> {
    pub fn new(ink: &'a Ink) -> Self {
        Self {
            ink,
            out: String::new(),
        }
    }

    pub fn line(&mut self, content: &str) {
        self.out.push_str(&self.ink.line(content));
    }

    pub fn blank(&mut self) {
        self.line("");
    }

    pub fn rule(&mut self, width: usize) {
        let rule = self.ink.fg(self.ink.p.hairline, &"─".repeat(width));
        self.line(&rule);
    }

    /// `STRATUM  plan  [DRY-RUN]  context`: the mode sits in the header of every command.
    pub fn header(&mut self, command: &str, live: bool, context: &str) {
        let ink = self.ink;
        let mode = if live {
            ink.bold(&ink.fg(ink.p.danger, "[LIVE]"))
        } else {
            ink.bold(&ink.fg(ink.p.safe, "[DRY-RUN]"))
        };
        self.blank();
        self.line(&format!(
            "{}  {}  {mode}  {}",
            ink.bold("STRATUM"),
            ink.hot(command),
            ink.secondary(context)
        ));
        self.blank();
    }

    /// A muted label over the lines that follow.
    pub fn label(&mut self, text: &str) {
        let label = self.ink.muted(text);
        self.line(&label);
    }

    /// The closing line of a command.
    pub fn sign_off(&mut self, text: &str) {
        self.blank();
        self.line(text);
        self.blank();
    }

    pub fn finish(self) -> String {
        self.out
    }
}

pub struct Cell {
    pub text: String,
    pub fg: Option<Rgb>,
}

impl Cell {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            fg: None,
        }
    }

    pub fn colored(text: impl Into<String>, fg: Rgb) -> Self {
        Self {
            text: text.into(),
            fg: Some(fg),
        }
    }
}

pub struct Col {
    pub head: &'static str,
    pub right: bool,
}

pub const fn col(head: &'static str) -> Col {
    Col { head, right: false }
}

pub const fn col_right(head: &'static str) -> Col {
    Col { head, right: true }
}

pub fn width_of(s: &str) -> usize {
    s.chars().count()
}

pub fn truncate(s: &str, width: usize) -> String {
    if width_of(s) <= width {
        s.to_string()
    } else if width <= 1 {
        "…".repeat(width)
    } else {
        let head: String = s.chars().take(width - 1).collect();
        format!("{head}…")
    }
}

pub fn pad(s: &str, width: usize, right: bool) -> String {
    let fill = " ".repeat(width.saturating_sub(width_of(s)));
    if right {
        format!("{fill}{s}")
    } else {
        format!("{s}{fill}")
    }
}

const GAP: usize = 2;

/// A hairline table: a muted header, one rule, rows. No boxes. Column `flex` gives way when
/// the table is wider than the canvas. Returns the drawn width.
pub fn table(page: &mut Page<'_>, cols: &[Col], rows: &[Vec<Cell>], flex: usize) -> usize {
    let mut widths: Vec<usize> = cols.iter().map(|c| width_of(c.head)).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate().take(widths.len()) {
            widths[i] = widths[i].max(width_of(&cell.text));
        }
    }
    let gaps = GAP * cols.len().saturating_sub(1);
    let total: usize = widths.iter().sum::<usize>() + gaps;
    if total > page.ink.width && flex < widths.len() {
        let others = total - widths[flex];
        widths[flex] = page.ink.width.saturating_sub(others).max(12);
    }
    let drawn: usize = widths.iter().sum::<usize>() + gaps;
    let sep = " ".repeat(GAP);

    let head: Vec<String> = cols
        .iter()
        .zip(&widths)
        .map(|(c, w)| page.ink.muted(&pad(c.head, *w, c.right)))
        .collect();
    page.line(&head.join(&sep));
    page.rule(drawn);
    for row in rows {
        let cells: Vec<String> = row
            .iter()
            .zip(cols.iter().zip(&widths))
            .map(|(cell, (c, w))| {
                let text = pad(&truncate(&cell.text, *w), *w, c.right);
                match cell.fg {
                    Some(fg) => page.ink.fg(fg, &text),
                    None => text,
                }
            })
            .collect();
        page.line(cells.join(&sep).trim_end());
    }
    drawn
}

/// A horizontal bar of `width` cells with eighth-block resolution.
pub fn bar(value: f64, max: f64, width: usize) -> String {
    const PARTIAL: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    if max <= 0.0 || value <= 0.0 || width == 0 {
        return " ".repeat(width);
    }
    let eighths = ((value / max).clamp(0.0, 1.0) * (width * 8) as f64).round() as usize;
    let eighths = eighths.max(1);
    let (full, rest) = (eighths / 8, eighths % 8);
    let mut out = "█".repeat(full);
    if rest > 0 && full < width {
        out.push(PARTIAL[rest]);
    }
    pad(&out, width, false)
}

/// A one-line progress bar: `━━━━━━━━╸───────`.
pub fn progress(ink: &Ink, done: usize, total: usize, width: usize) -> String {
    let filled = (done.min(total) * width)
        .checked_div(total)
        .unwrap_or(width);
    format!(
        "{}{}",
        ink.hot(&"━".repeat(filled)),
        ink.fg(ink.p.hairline, &"─".repeat(width - filled))
    )
}

/// Bars for a set of labelled values on one shared scale.
pub fn bar_chart(page: &mut Page<'_>, rows: &[(String, f64, String)]) {
    let max = rows.iter().map(|r| r.1).fold(0.0_f64, f64::max);
    let label_w = rows.iter().map(|r| width_of(&r.0)).max().unwrap_or(0);
    let value_w = rows.iter().map(|r| width_of(&r.2)).max().unwrap_or(0);
    let bar_w = page
        .ink
        .width
        .saturating_sub(label_w + value_w + 2 * GAP)
        .clamp(8, 44);
    for (label, value, shown) in rows {
        let line = format!(
            "{}  {}  {}",
            page.ink.secondary(&pad(label, label_w, false)),
            page.ink.hot(&bar(*value, max, bar_w)),
            pad(shown, value_w, true)
        );
        page.line(&line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_scale_and_never_vanish_for_small_values() {
        assert_eq!(bar(10.0, 10.0, 4), "████");
        assert_eq!(bar(5.0, 10.0, 4), "██  ");
        assert_eq!(bar(0.001, 10.0, 4), "▏   ");
        assert_eq!(bar(0.0, 10.0, 4), "    ");
    }

    #[test]
    fn truncation_keeps_width() {
        assert_eq!(truncate("kernel.irq.gpu_msi_mode", 10), "kernel.ir…");
        assert_eq!(width_of(&truncate("kernel.irq.gpu_msi_mode", 10)), 10);
        assert_eq!(truncate("short", 10), "short");
    }

    #[test]
    fn plain_ink_emits_no_escape_codes() {
        let ink = Ink {
            p: stratum_theme::ThemeId::OxideHaze.palette(),
            color: false,
            width: 80,
        };
        let mut page = Page::new(&ink);
        page.header("plan", false, "COHENPC");
        let out = page.finish();
        assert!(!out.contains('\x1b'));
        assert!(out.contains("STRATUM  plan  [DRY-RUN]  COHENPC"));
    }
}
