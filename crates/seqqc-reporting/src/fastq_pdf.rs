//! Professional, local FASTQ PDFs generated from the canonical report model.
// These casts affect drawing coordinates only; canonical numeric values are retained.
#![allow(clippy::cast_precision_loss)]
mod charts;
mod font_widths;
mod layout;
use crate::{CanonicalReport, FastqOverviewRow, SourceArtifact, encode_pdf, fastq_overview};
use layout::{Document, Font, MUTED, NAVY, TEAL, WIDTH, wrap};

pub(super) fn render(report: &CanonicalReport, sources: Option<&[SourceArtifact]>) -> Vec<u8> {
    let rows = fastq_overview(report);
    let mut doc = Document::new();
    overview(&mut doc, report, &rows);
    charts::pages(&mut doc, report, &rows);
    files(&mut doc, report, &rows, sources);
    methods(&mut doc, report, &rows);
    provenance(&mut doc, report, sources);
    encode(&doc.finish(), report, sources)
}

/// Shares the professional vector layout while retaining alignment definitions.
pub(super) fn render_alignment(
    report: &CanonicalReport,
    sources: Option<&[SourceArtifact]>,
) -> Vec<u8> {
    let mut doc = Document::new();
    doc.page("BAM / CRAM quality report");
    doc.paragraph(
        &format!(
            "{} | {} | {}",
            report.assay,
            report.project_context.replace('_', " "),
            report.generated_at
        ),
        9.0,
        Font::Body,
        NAVY,
    );
    let groups = report
        .metrics
        .iter()
        .map(|metric| metric.scope.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    doc.gap(10.0);
    doc.cards(&[
        ("INPUT FILES", groups.len().to_string()),
        (
            "RECORDS",
            total(
                report
                    .metrics
                    .iter()
                    .filter(|m| m.id == "alignment.records.total")
                    .map(|m| Some(m.value)),
            ),
        ),
        (
            "PRIMARY RECORDS",
            total(
                report
                    .metrics
                    .iter()
                    .filter(|m| m.id == "alignment.reads.primary")
                    .map(|m| Some(m.value)),
            ),
        ),
    ]);
    doc.section("01 / Interpretation status");
    doc.paragraph("Descriptive per-file measurements. No biological pass/fail classification was applied. Duplicate and pairing values count supplied flags; they do not detect duplicates or confirm sample identity.",9.0,Font::Body,NAVY);
    doc.section("02 / Methods and limitations");
    for method in &report.methods {
        doc.paragraph(
            &format!("{} | {}", method.id, method.version),
            8.5,
            Font::Mono,
            NAVY,
        );
    }
    for limitation in &report.limitations {
        doc.paragraph(limitation, 8.5, Font::Body, NAVY);
        doc.gap(5.0);
    }
    for scope in groups {
        alignment_file(&mut doc, report, sources, scope);
    }
    provenance(&mut doc, report, sources);
    encode(&doc.finish(), report, sources)
}

fn alignment_file(
    doc: &mut Document,
    report: &CanonicalReport,
    sources: Option<&[SourceArtifact]>,
    scope: &str,
) {
    doc.page("Alignment file measurements");
    let metrics = report
        .metrics
        .iter()
        .filter(|metric| metric.scope.id == scope)
        .collect::<Vec<_>>();
    let source =
        sources.and_then(|sources| sources.iter().find(|source| source.artifact_id == scope));
    let filename = source.map_or(scope, |source| source.relative_path.as_str());
    doc.paragraph(filename, 11.0, Font::Bold, TEAL);
    let data = metrics
        .iter()
        .map(|metric| {
            vec![
                metric
                    .label
                    .strip_prefix(&format!("{filename} · "))
                    .unwrap_or(&metric.label)
                    .to_owned(),
                number(
                    Some(metric.value),
                    if metric.value_type == "integer" { 0 } else { 6 },
                ),
                metric.unit.clone(),
            ]
        })
        .collect::<Vec<_>>();
    doc.table(
        &["METRIC", "VALUE", "UNIT"],
        &[335.0, 105.0, 71.0],
        &data,
        &[1],
        "Alignment measurements (continued)",
    );
    doc.section("Denominators and definitions");
    for metric in metrics {
        doc.paragraph(
            &format!("{}: {}", metric.id, metric.explanation),
            7.5,
            Font::Body,
            MUTED,
        );
        doc.gap(4.0);
    }
    if let Some(source) = source {
        doc.paragraph(
            &format!("Raw input: {} bytes | {}", source.bytes, source.sha256),
            7.5,
            Font::Mono,
            MUTED,
        );
    }
}

fn overview(doc: &mut Document, report: &CanonicalReport, rows: &[FastqOverviewRow]) {
    doc.page("FASTQ quality report");
    doc.paragraph(
        &format!(
            "{} | {} | Phred+33 declared",
            report.assay,
            report.project_context.replace('_', " ")
        ),
        9.0,
        Font::Body,
        NAVY,
    );
    doc.paragraph(
        &format!("Analysis generated {}", report.generated_at),
        8.0,
        Font::Body,
        MUTED,
    );
    doc.gap(10.0);
    doc.cards(&[
        ("INPUT FILES", rows.len().to_string()),
        ("READ RECORDS", total(rows.iter().map(|row| row.reads))),
        ("BASE POSITIONS", total(rows.iter().map(|row| row.bases))),
    ]);
    doc.section("01 / Per-file overview");
    let data = rows
        .iter()
        .map(|row| {
            vec![
                row.filename.clone(),
                number(row.reads, 0),
                number(row.bases, 0),
                number(row.mean_length, 2),
                percent(row.q20),
                percent(row.q30),
                percent(row.gc),
                percent(row.n),
            ]
        })
        .collect::<Vec<_>>();
    doc.table(
        &[
            "FILE", "READS", "BASES", "MEAN bp", "Q20 %", "Q30 %", "GC %", "N %",
        ],
        &[163.0, 41.0, 57.0, 50.0, 50.0, 50.0, 50.0, 50.0],
        &data,
        &[1, 2, 3, 4, 5, 6, 7],
        "Per-file overview (continued)",
    );
    doc.paragraph("Summary percentages are rounded to two decimals. File-detail tables retain canonical values.", 7.5, Font::Body, MUTED);
    chart(doc, rows);
    doc.section("Interpretation status");
    doc.paragraph("Measurements were calculated. Assay-specific pass/fail thresholds have not been applied. Project assay and context are operator-selected settings.", 9.0, Font::Body, NAVY);
}

fn chart(doc: &mut Document, rows: &[FastqOverviewRow]) {
    doc.section("02 / Q30 comparison");
    let x = 214.0;
    let width = 283.0;
    for (index, row) in rows.iter().enumerate() {
        let mut name = wrap(&row.filename, 165.0, 8.0, Font::Body);
        if name.len() > 3 {
            name = wrap(
                &format!("File {} (see overview)", index + 1),
                165.0,
                8.0,
                Font::Body,
            );
        }
        let height = (name.len().max(1) as f64 * 10.0 + 5.0).max(16.0);
        if doc.ensure(height + 16.0) {
            doc.paragraph("Q30 comparison (continued)", 9.0, Font::Bold, TEAL);
        }
        for (index, line) in name.iter().enumerate() {
            doc.text(
                42.0,
                doc.y - index as f64 * 10.0,
                8.0,
                Font::Body,
                NAVY,
                line,
            );
        }
        doc.rect(x, doc.y - 1.0, width, 7.0, "0.95 0.97 0.98");
        if let Some(value) = row.q30.filter(|value| (0.0..=1.0).contains(value)) {
            doc.rect(x, doc.y - 1.0, width * value, 7.0, TEAL);
        }
        doc.text(506.0, doc.y, 7.5, Font::Mono, TEAL, &percent(row.q30));
        doc.gap(height);
    }
    doc.ensure(14.0);
    for (offset, label) in [
        (0.0, "0%"),
        (width / 2.0 - 7.0, "50%"),
        (width - 15.0, "100%"),
    ] {
        doc.text(x + offset, doc.y, 7.0, Font::Body, MUTED, label);
    }
    doc.gap(9.0);
}

fn files(
    doc: &mut Document,
    report: &CanonicalReport,
    rows: &[FastqOverviewRow],
    sources: Option<&[SourceArtifact]>,
) {
    doc.page("File measurements");
    for row in rows {
        let metrics = report
            .metrics
            .iter()
            .filter(|metric| metric.scope == row.scope)
            .collect::<Vec<_>>();
        let names = wrap(&row.filename, WIDTH, 11.0, Font::Bold).len();
        doc.ensure(106.0 + metrics.len() as f64 * 14.0 + names as f64 * 14.0);
        doc.paragraph(&row.filename, 11.0, Font::Bold, TEAL);
        doc.paragraph(
            &format!("Artifact: {}", row.scope.id),
            7.5,
            Font::Body,
            MUTED,
        );
        let data = metrics
            .iter()
            .map(|metric| {
                vec![
                    metric
                        .label
                        .rsplit_once(" · ")
                        .map_or(metric.label.as_str(), |(_, label)| label)
                        .to_owned(),
                    metric.value.to_string(),
                    metric.unit.clone(),
                ]
            })
            .collect::<Vec<_>>();
        doc.table(
            &["MEASUREMENT", "CANONICAL VALUE", "UNIT"],
            &[237.0, 183.0, 91.0],
            &data,
            &[1],
            &format!("Artifact: {}", row.scope.id),
        );
        for finding in report
            .findings
            .iter()
            .filter(|finding| finding.scope == row.scope)
        {
            doc.paragraph(
                &format!("{}: {}", finding.status.label(), finding.observation),
                7.5,
                Font::Body,
                MUTED,
            );
            doc.paragraph(
                &format!("Next: {}", finding.next_action),
                7.5,
                Font::Body,
                MUTED,
            );
        }
        if let Some(source) = sources.and_then(|sources| {
            sources
                .iter()
                .find(|source| source.artifact_id == row.scope.id)
        }) {
            doc.paragraph(
                &format!("{} bytes | {}", source.bytes, source.sha256),
                7.0,
                Font::Mono,
                MUTED,
            );
        }
        doc.gap(9.0);
    }
}

fn methods(doc: &mut Document, report: &CanonicalReport, rows: &[FastqOverviewRow]) {
    doc.page("Method & interpretation");
    for method in &report.methods {
        doc.paragraph(
            &format!("Method: {} | Version: {}", method.id, method.version),
            9.0,
            Font::Body,
            NAVY,
        );
    }
    doc.section("How to read the measurements");
    for text in [
        "Yield and length: reads count complete FASTQ records. Base positions include all sequence positions. Lengths are reported in bases.",
        "Quality fractions: Q20 and Q30 count positions at or above the respective Phred score and divide by all base positions.",
        "Composition: GC and A/C/G/T fractions use called A/C/G/T positions. N uses all sequence positions.",
        "Missingness and status: undefined values are n/a, never substituted with zero. Not evaluated refers to biological interpretation, not failed computation.",
    ] {
        doc.paragraph(text, 8.5, Font::Body, NAVY);
    }
    doc.section("Metric identifier reference");
    let mut seen = std::collections::BTreeSet::new();
    let data = report
        .metrics
        .iter()
        .filter(|metric| seen.insert(&metric.id))
        .map(|metric| {
            vec![
                metric
                    .label
                    .rsplit_once(" · ")
                    .map_or(metric.label.as_str(), |(_, label)| label)
                    .to_owned(),
                metric.id.clone(),
            ]
        })
        .collect::<Vec<_>>();
    doc.table(
        &["MEASUREMENT", "CANONICAL IDENTIFIER"],
        &[210.0, 301.0],
        &data,
        &[],
        "Metric identifier reference (continued)",
    );
    doc.section("Limitations");
    for (index, limitation) in report.limitations.iter().enumerate() {
        doc.paragraph(
            &format!("{}. {limitation}", index + 1),
            8.0,
            Font::Body,
            MUTED,
        );
    }
    for finding in report
        .findings
        .iter()
        .filter(|finding| !rows.iter().any(|row| row.scope == finding.scope))
    {
        doc.section(&finding.title);
        doc.paragraph(
            &format!("{}: {}", finding.status.label(), finding.observation),
            8.0,
            Font::Body,
            NAVY,
        );
        doc.paragraph(
            &format!("Next: {}", finding.next_action),
            8.0,
            Font::Body,
            MUTED,
        );
    }
    doc.paragraph("Non-ASCII characters are displayed as Unicode escape sequences. Original text and exact values remain in the embedded JSON record.", 7.5, Font::Body, MUTED);
}

fn provenance(doc: &mut Document, report: &CanonicalReport, sources: Option<&[SourceArtifact]>) {
    doc.page("Provenance & audit record");
    for (label, value) in [
        ("Report ID", &report.report_id),
        ("Source run ID", &report.source_run_id),
        ("Generated at (UTC)", &report.generated_at),
        ("Input folder (canonical)", &report.input_root),
        ("Report content digest", &report.content_digest),
        ("Source manifest digest", &report.source_manifest_digest),
    ] {
        doc.ensure(45.0);
        doc.paragraph(label, 8.0, Font::Bold, MUTED);
        doc.paragraph(value, 7.5, Font::Mono, NAVY);
    }
    if let Some(sources) = sources {
        doc.section("Source file fingerprints");
        for source in sources {
            doc.ensure(58.0);
            doc.paragraph(&source.relative_path, 9.0, Font::Bold, NAVY);
            doc.paragraph(
                &format!("{} bytes | {}", source.bytes, source.artifact_id),
                7.5,
                Font::Body,
                MUTED,
            );
            doc.paragraph(&source.sha256, 7.0, Font::Mono, MUTED);
        }
        doc.paragraph("Original report.json and source-artifacts.json are embedded as PDF attachments. They retain full values, identifiers, explanations and source fingerprints.", 8.0, Font::Body, MUTED);
    } else {
        doc.paragraph("The original report.json is embedded as a PDF attachment. A source manifest was not supplied to this rendering.", 8.0, Font::Body, MUTED);
    }
}

fn number(value: Option<f64>, decimals: usize) -> String {
    value.map_or_else(
        || "n/a".to_owned(),
        |value| {
            let value = format!("{value:.decimals$}");
            if decimals != 0 {
                return value;
            }
            let mut grouped = String::new();
            for (index, digit) in value.chars().enumerate() {
                if index > 0
                    && (value.len() - index).is_multiple_of(3)
                    && digit.is_ascii_digit()
                    && !grouped.ends_with('-')
                {
                    grouped.push(',');
                }
                grouped.push(digit);
            }
            grouped
        },
    )
}
fn percent(value: Option<f64>) -> String {
    value.map_or_else(
        || "n/a".to_owned(),
        |value| format!("{:.2}%", value * 100.0),
    )
}
fn total(values: impl Iterator<Item = Option<f64>>) -> String {
    values
        .collect::<Option<Vec<_>>>()
        .map(|values| values.iter().sum::<f64>())
        .filter(|value| value.is_finite() && *value <= 9_007_199_254_740_992.0)
        .map_or_else(|| "n/a".to_owned(), |value| number(Some(value), 0))
}

fn encode(
    pages: &[String],
    report: &CanonicalReport,
    sources: Option<&[SourceArtifact]>,
) -> Vec<u8> {
    let kids = (0..pages.len())
        .map(|index| format!("{} 0 R", 6 + index * 2))
        .collect::<Vec<_>>()
        .join(" ");
    let mut objects = vec![
        String::new(),
        format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>".to_owned(),
    ];
    for (index, stream) in pages.iter().enumerate() {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {} 0 R >>", 7 + index*2));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ));
    }
    let mut attachments = vec![(
        "report.json",
        serde_json::to_string_pretty(report).expect("canonical model serializes"),
    )];
    if let Some(sources) = sources {
        attachments.push((
            "source-artifacts.json",
            serde_json::to_string_pretty(sources).expect("source manifest serializes"),
        ));
    }
    let mut names = Vec::new();
    for (name, data) in attachments {
        let embedded = objects.len() + 1;
        objects.push(format!("<< /Type /EmbeddedFile /Subtype /application#2Fjson /Length {} >>\nstream\n{data}\nendstream", data.len()));
        let spec = objects.len() + 1;
        objects.push(format!(
            "<< /Type /Filespec /F ({name}) /UF ({name}) /EF << /F {embedded} 0 R >> >>"
        ));
        names.push(format!("({name}) {spec} 0 R"));
    }
    objects[0] = format!(
        "<< /Type /Catalog /Pages 2 0 R /Names << /EmbeddedFiles << /Names [{}] >> >> >>",
        names.join(" ")
    );
    encode_pdf(&objects)
}
