//! Per-artifact pages with intact metric/finding blocks and repeated context.

use std::fmt::Write as _;

use crate::{CanonicalReport, ascii_pdf_text, encode_pdf, fastq_overview, wrapped_pdf_lines};

const PAGE_LINES: usize = 54;

struct Page {
    title: String,
    lines: Vec<String>,
}

struct Document {
    pages: Vec<Page>,
}

impl Document {
    fn section(&mut self, title: &str) {
        self.pages.push(Page {
            title: title.to_owned(),
            lines: Vec::new(),
        });
    }

    fn block(&mut self, lines: &[String]) {
        let wrapped = wrapped_pdf_lines(lines);
        let page = self.pages.last().expect("section started");
        if !page.lines.is_empty() && page.lines.len() + wrapped.len() > PAGE_LINES {
            let title = page.title.clone();
            self.section(&title);
        }
        // Oversized blocks still retain every character and repeat the page context.
        for line in wrapped {
            if self.pages.last().expect("section started").lines.len() == PAGE_LINES {
                let title = self.pages.last().expect("section started").title.clone();
                self.section(&title);
            }
            self.pages
                .last_mut()
                .expect("section started")
                .lines
                .push(line);
        }
    }
}

pub(super) fn render(report: &CanonicalReport) -> Vec<u8> {
    let mut document = Document { pages: Vec::new() };
    document.section("FASTQ QC - all-file overview");
    document.block(&[
        format!(
            "Assay: {} | Context: {}",
            report.assay, report.project_context
        ),
        format!("Generated: {}", report.generated_at),
        format!("Source folder: {}", report.input_root),
        format!("Report: {}", report.report_id),
        format!("Content digest: {}", report.content_digest),
        format!("Source manifest digest: {}", report.source_manifest_digest),
        String::new(),
        "Phred+33 was declared by the operator. Values are descriptive.".to_owned(),
        "Not evaluated refers to biological interpretation, not failed computation.".to_owned(),
        "Percentages below are rounded to two decimals; file pages retain raw values.".to_owned(),
        "Non-ASCII text is represented with Unicode escape sequences.".to_owned(),
        String::new(),
    ]);
    let overview = fastq_overview(report);
    for row in &overview {
        document.block(&[
            row.filename.clone(),
            format!(
                "Reads: {} | Bases: {} | Mean length: {}",
                number(row.reads),
                number(row.bases),
                number(row.mean_length)
            ),
            format!(
                "Q20: {} | Q30: {} | GC: {} | N: {}",
                percent(row.q20),
                percent(row.q30),
                percent(row.gc),
                percent(row.n)
            ),
            String::new(),
        ]);
    }
    file_pages(&mut document, report, &overview);
    document.section("FASTQ QC - method and limitations");
    for finding in report
        .findings
        .iter()
        .filter(|finding| !overview.iter().any(|row| row.scope == finding.scope))
    {
        document.block(&[
            format!("Finding: {} - {}", finding.status.label(), finding.title),
            finding.observation.clone(),
            format!("Next: {}", finding.next_action),
            String::new(),
        ]);
    }
    for method in &report.methods {
        document.block(&[format!("Method: {} {}", method.id, method.version)]);
    }
    document.block(&[String::new()]);
    for limitation in &report.limitations {
        document.block(&[limitation.clone(), String::new()]);
    }
    document.block(&[
        "GC and A/C/G/T fractions use called A/C/G/T positions.".to_owned(),
        "Q20, Q30 and N fractions use all sequence positions.".to_owned(),
        "Unavailable overview values are marked n/a; no zero is substituted.".to_owned(),
    ]);
    encode(&document)
}

fn file_pages(
    document: &mut Document,
    report: &CanonicalReport,
    overview: &[crate::FastqOverviewRow],
) {
    for (index, row) in overview.iter().enumerate() {
        document.section(&format!(
            "FASTQ QC - file {} of {}",
            index + 1,
            overview.len()
        ));
        document.block(&[
            row.filename.clone(),
            format!("Artifact: {}", row.scope.id),
            "Values calculated; assay-specific interpretation is not evaluated.".to_owned(),
            String::new(),
        ]);
        for metric in report
            .metrics
            .iter()
            .filter(|metric| metric.scope == row.scope)
        {
            let label = metric
                .label
                .rsplit_once(" · ")
                .map_or(metric.label.as_str(), |(_, label)| label);
            document.block(&[
                format!("{label}: {} {}", metric.value, metric.unit),
                format!("  {} | {}", metric.id, metric.status.label()),
            ]);
        }
        for finding in report
            .findings
            .iter()
            .filter(|finding| finding.scope == row.scope)
        {
            document.block(&[
                String::new(),
                format!("Finding: {} - {}", finding.status.label(), finding.title),
                finding.observation.clone(),
                format!("Next: {}", finding.next_action),
            ]);
        }
    }
}

fn number(value: Option<f64>) -> String {
    value.map_or_else(|| "n/a".to_owned(), |value| value.to_string())
}

fn percent(value: Option<f64>) -> String {
    value.map_or_else(
        || "n/a".to_owned(),
        |value| format!("{:.2}%", value * 100.0),
    )
}

fn encode(document: &Document) -> Vec<u8> {
    let kids = (0..document.pages.len())
        .map(|index| format!("{} 0 R", 5 + index * 2))
        .collect::<Vec<_>>()
        .join(" ");
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{kids}] /Count {} >>",
            document.pages.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_owned(),
    ];
    for (index, page) in document.pages.iter().enumerate() {
        let mut stream = format!(
            "0.03 0.25 0.28 rg BT /F2 17 Tf 48 788 Td ({}) Tj ET 0.1 0.15 0.18 rg BT /F1 9.5 Tf 48 754 Td 12 TL ",
            ascii_pdf_text(&page.title)
        );
        for line in &page.lines {
            let _ = write!(stream, "({}) Tj T* ", ascii_pdf_text(line));
        }
        let _ = write!(
            stream,
            "ET BT /F1 9 Tf 48 35 Td (SeqQC Studio | Page {} of {}) Tj ET",
            index + 1,
            document.pages.len()
        );
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>", 6 + index * 2));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ));
    }
    encode_pdf(&objects)
}
