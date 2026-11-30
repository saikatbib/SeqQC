//! Small offline vector layout engine for the native report exporter.
// Coordinate casts below operate on bounded page slices and wrapped lines.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use std::fmt::Write as _;

use super::font_widths::{HELVETICA, HELVETICA_BOLD};
use crate::ascii_pdf_text;

pub(super) const WIDTH: f64 = 511.0;
const LEFT: f64 = 42.0;
const BOTTOM: f64 = 58.0;
pub(super) const NAVY: &str = "0.075 0.184 0.255";
pub(super) const TEAL: &str = "0 0.49 0.51";
pub(super) const MUTED: &str = "0.36 0.44 0.5";
const TEXT: &str = "0.14 0.23 0.29";
const PALE: &str = "0.93 0.96 0.965";
const LIGHT: &str = "0.96 0.97 0.98";

#[derive(Clone, Copy)]
pub(super) enum Font {
    Body,
    Bold,
    Mono,
}

pub(super) struct Document {
    pub pages: Vec<String>,
    pub y: f64,
    title: String,
}

impl Document {
    pub fn new() -> Self {
        Self {
            pages: Vec::new(),
            y: 0.0,
            title: String::new(),
        }
    }

    pub fn page(&mut self, title: &str) {
        title.clone_into(&mut self.title);
        self.pages.push("q\n".to_owned());
        self.rect(0.0, 799.0, 595.0, 43.0, NAVY);
        self.rect(0.0, 796.0, 595.0, 3.0, TEAL);
        self.text(LEFT, 816.0, 12.0, Font::Bold, "1 1 1", "SeqQC STUDIO");
        self.text(
            354.0,
            817.0,
            7.2,
            Font::Body,
            "0.74 0.88 0.89",
            "LOCAL SEQUENCING QUALITY CONTROL",
        );
        self.text(LEFT, 758.0, 24.0, Font::Bold, NAVY, title);
        self.y = 736.0;
    }

    pub fn ensure(&mut self, height: f64) -> bool {
        if self.y - height < BOTTOM && self.y < 736.0 {
            let title = self.title.clone();
            self.page(&title);
            true
        } else {
            false
        }
    }

    pub fn gap(&mut self, height: f64) {
        self.y -= height;
    }

    pub fn section(&mut self, title: &str) {
        self.ensure(43.0);
        self.gap(10.0);
        self.paragraph(title, 12.0, Font::Bold, NAVY);
        self.gap(2.0);
    }

    pub fn paragraph(&mut self, value: &str, size: f64, font: Font, color: &str) {
        for line in wrap(value, WIDTH, size, font) {
            self.ensure(size + 4.0);
            self.text(LEFT, self.y, size, font, color, &line);
            self.gap(size + 3.0);
        }
        self.gap(4.0);
    }

    pub fn text(&mut self, x: f64, y: f64, size: f64, font: Font, color: &str, value: &str) {
        let font = match font {
            Font::Body => "F1",
            Font::Bold => "F2",
            Font::Mono => "F3",
        };
        let value = ascii_pdf_text(&ascii(value));
        let _ = writeln!(
            self.stream(),
            "{color} rg BT /{font} {size} Tf {x:.2} {y:.2} Td ({value}) Tj ET"
        );
    }

    pub fn rect(&mut self, x: f64, y: f64, width: f64, height: f64, color: &str) {
        let _ = writeln!(
            self.stream(),
            "{color} rg {x:.2} {y:.2} {width:.2} {height:.2} re f"
        );
    }

    pub fn line(&mut self, from: (f64, f64), to: (f64, f64), color: &str, width: f64) {
        let _ = writeln!(
            self.stream(),
            "{color} RG {width} w {:.2} {:.2} m {:.2} {:.2} l S",
            from.0,
            from.1,
            to.0,
            to.1
        );
    }

    pub fn sector(&mut self, center: (f64, f64), radius: f64, start: f64, sweep: f64, color: &str) {
        let (cx, cy) = center;
        let segments = (sweep.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
        let delta = sweep / segments as f64;
        let (sin, cos) = start.sin_cos();
        let _ = write!(
            self.stream(),
            "{color} rg {cx:.2} {cy:.2} m {:.2} {:.2} l ",
            cx + radius * cos,
            cy + radius * sin
        );
        for index in 0..segments {
            let a = start + index as f64 * delta;
            let b = a + delta;
            let k = 4.0 / 3.0 * (delta / 4.0).tan();
            let (sa, ca) = a.sin_cos();
            let (sb, cb) = b.sin_cos();
            let _ = write!(
                self.stream(),
                "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c ",
                cx + radius * (ca - k * sa),
                cy + radius * (sa + k * ca),
                cx + radius * (cb + k * sb),
                cy + radius * (sb - k * cb),
                cx + radius * cb,
                cy + radius * sb
            );
        }
        self.stream().push_str("h f\n");
    }

    pub fn cards(&mut self, values: &[(&str, String)]) {
        self.ensure(70.0);
        let width = (WIDTH - 20.0) / 3.0;
        for (index, (label, value)) in values.iter().enumerate() {
            let x = LEFT + index as f64 * (width + 10.0);
            self.rect(x, self.y - 57.0, width, 63.0, PALE);
            self.text(x + 11.0, self.y - 10.0, 8.0, Font::Body, MUTED, label);
            let size = 22.0_f64.min((width - 22.0) / measure(value, 1.0, Font::Bold).max(1.0));
            self.text(x + 11.0, self.y - 39.0, size, Font::Bold, NAVY, value);
        }
        self.gap(74.0);
    }

    pub fn table(
        &mut self,
        headers: &[&str],
        widths: &[f64],
        rows: &[Vec<String>],
        numeric: &[usize],
        context: &str,
    ) {
        self.ensure(48.0);
        self.table_header(headers, widths);
        for (row_index, row) in rows.iter().enumerate() {
            let cells = row
                .iter()
                .enumerate()
                .map(|(index, text)| wrap(text, widths[index] - 12.0, 9.0, Font::Body))
                .collect::<Vec<_>>();
            let lines = cells.iter().map(Vec::len).max().unwrap_or(1);
            // Each slice is bounded even for a filename longer than an entire page.
            let mut offset = 0;
            while offset < lines {
                if self.y < BOTTOM + 18.0 {
                    self.ensure(30.0);
                    self.paragraph(context, 9.0, Font::Bold, TEAL);
                    self.table_header(headers, widths);
                }
                let available = ((self.y - BOTTOM - 4.0) / 11.0).floor().max(1.0) as usize;
                let take = (lines - offset).min(available);
                let height = take as f64 * 11.0 + 4.0;
                self.rect(
                    LEFT,
                    self.y - height,
                    WIDTH,
                    height,
                    if row_index % 2 == 0 { "1 1 1" } else { LIGHT },
                );
                let mut x = LEFT;
                for (index, cell) in cells.iter().enumerate() {
                    for (line, text) in cell.iter().skip(offset).take(take).enumerate() {
                        let numeric = numeric.contains(&index);
                        let text_x = if numeric {
                            x + widths[index] - 6.0 - measure(text, 9.0, Font::Body)
                        } else {
                            x + 5.0
                        };
                        self.text(
                            text_x,
                            self.y - 10.0 - line as f64 * 11.0,
                            9.0,
                            Font::Body,
                            TEXT,
                            text,
                        );
                    }
                    x += widths[index];
                }
                self.y -= height;
                offset += take;
            }
        }
        self.gap(7.0);
    }

    fn table_header(&mut self, headers: &[&str], widths: &[f64]) {
        self.rect(LEFT, self.y - 20.0, WIDTH, 20.0, NAVY);
        let mut x = LEFT;
        for (label, width) in headers.iter().zip(widths) {
            self.text(x + 5.0, self.y - 13.0, 7.5, Font::Bold, "1 1 1", label);
            x += width;
        }
        self.gap(20.0);
    }

    pub fn finish(mut self) -> Vec<String> {
        let count = self.pages.len();
        for index in 0..count {
            self.pages[index].push_str("0.86 0.9 0.92 RG 0.5 w 42 39 m 553 39 l S\n");
            let footer = format!("{} / {count}", index + 1);
            let footer_x = 553.0 - footer.len() as f64 * 4.5;
            let stream = &mut self.pages[index];
            let _ = writeln!(
                stream,
                "{MUTED} rg BT /F1 7.5 Tf 42 26 Td (INVESTIGATIONAL | Descriptive FASTQ evidence) Tj ET BT /F3 7.5 Tf {footer_x:.2} 26 Td ({footer}) Tj ET Q"
            );
        }
        self.pages
    }

    fn stream(&mut self) -> &mut String {
        self.pages.last_mut().expect("page started")
    }
}

fn ascii(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if ch.is_ascii_graphic() || ch == ' ' {
                ch.to_string()
            } else {
                ch.escape_default().to_string()
            }
        })
        .collect()
}

fn advance(ch: char, font: Font) -> f64 {
    if matches!(font, Font::Mono) {
        return 0.6;
    }
    let widths = if matches!(font, Font::Bold) {
        &HELVETICA_BOLD
    } else {
        &HELVETICA
    };
    let index = usize::try_from(u32::from(ch))
        .unwrap_or(32)
        .saturating_sub(32);
    f64::from(widths.get(index).copied().unwrap_or(600)) / 1000.0
}

fn measure(text: &str, size: f64, font: Font) -> f64 {
    ascii(text).chars().map(|ch| advance(ch, font) * size).sum()
}

/// Wrap using advance widths for the standard PDF fonts, after lossless ASCII escaping.
pub(super) fn wrap(text: &str, width: f64, size: f64, font: Font) -> Vec<String> {
    let text = ascii(text);
    let mut output = Vec::new();
    let mut remaining = text.as_str();
    while !remaining.is_empty() {
        let mut used = 0.0;
        let mut end = remaining.len();
        for (index, ch) in remaining.char_indices() {
            let units = advance(ch, font);
            if used + units * size > width && index > 0 {
                end = index;
                break;
            }
            used += units * size;
        }
        if end < remaining.len() {
            end = remaining[..end]
                .rfind(' ')
                .filter(|&index| index > 0)
                .unwrap_or(end);
        }
        output.push(remaining[..end].to_owned());
        remaining = remaining[end..].trim_start_matches(' ');
    }
    if output.is_empty() {
        output.push(String::new());
    }
    output
}
