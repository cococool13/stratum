//! A little colour, taken from the terminal's own palette so it suits any background.

use std::io::IsTerminal;

pub struct Ink {
    color: bool,
}

impl Ink {
    pub fn detect() -> Self {
        let plain = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        Self { color: !plain && std::io::stdout().is_terminal() }
    }

    #[cfg(test)]
    pub fn plain() -> Self {
        Self { color: false }
    }

    fn paint(&self, code: &str, text: &str) -> String {
        if self.color && !text.is_empty() { format!("\x1b[{code}m{text}\x1b[0m") } else { text.into() }
    }

    pub fn bold(&self, text: &str) -> String {
        self.paint("1", text)
    }

    pub fn dim(&self, text: &str) -> String {
        self.paint("2", text)
    }

    pub fn good(&self, text: &str) -> String {
        self.paint("32", text)
    }

    pub fn warn(&self, text: &str) -> String {
        self.paint("33", text)
    }

    pub fn bad(&self, text: &str) -> String {
        self.paint("31", text)
    }

    /// Breaks text at 78 columns and indents every line.
    #[allow(clippy::unused_self)]
    pub fn wrap(&self, text: &str, indent: usize) -> String {
        let pad = " ".repeat(indent);
        let mut lines = vec![pad.clone()];
        for word in text.split_whitespace() {
            let last = lines.len() - 1;
            if lines[last].chars().count() + word.chars().count() >= 78 && lines[last] != pad {
                lines.push(pad.clone());
            }
            let line = lines.len() - 1;
            if lines[line] != pad {
                lines[line].push(' ');
            }
            lines[line].push_str(word);
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_output_has_no_escape_codes_and_wraps() {
        let ink = Ink::plain();
        assert_eq!(ink.bold("x"), "x");
        let text = ink.wrap(&"word ".repeat(60), 4);
        assert!(text.lines().count() > 3);
        assert!(text.lines().all(|l| l.starts_with("    word") && l.chars().count() < 79));
    }
}
