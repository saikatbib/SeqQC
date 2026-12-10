//! Canonical, standalone report model and Milestone 0 exporters for `SeqQC`.

use std::fmt::{self, Write as _};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod fastq_overview;
mod fastq_pdf;
mod profile_exports;
pub use fastq_overview::{FastqOverviewRow, fastq_overview};

/// Evidence status used consistently by every report representation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    WithinExpectedRange,
    NeedsReview,
    NotEvaluated,
}

impl EvidenceStatus {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::WithinExpectedRange => "Within expected range",
            Self::NeedsReview => "Needs review",
            Self::NotEvaluated => "Not evaluated",
        }
    }
}

/// One normalized metric shown in every export format.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ReportMetric {
    pub schema_version: String,
    #[serde(rename = "metric_id")]
    pub id: String,
    pub scope: ReportScope,
    pub label: String,
    pub value: f64,
    pub value_type: String,
    pub unit: String,
    pub method: VersionedId,
    pub source_artifact_ids: Vec<String>,
    pub applicability: String,
    pub quality: String,
    pub computed_at: String,
    pub status: EvidenceStatus,
    pub explanation: String,
}

/// Versioned identifier shared by methods, rules, and threshold sources.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct VersionedId {
    pub id: String,
    pub version: String,
}

/// Scope attached to a canonical metric or finding.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReportScope {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
}

/// One normalized report finding.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReportFinding {
    pub schema_version: String,
    pub finding_id: String,
    pub rule: VersionedId,
    pub scope: ReportScope,
    pub title: String,
    pub status: EvidenceStatus,
    pub severity: u8,
    pub metric_ids: Vec<String>,
    pub threshold_source: VersionedId,
    pub evidence_quality: String,
    pub content_key: String,
    pub content_version: String,
    pub generated_at: String,
    pub observation: String,
    pub next_action: String,
}

/// Application-owned canonical report used by the dashboard and exporters.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct CanonicalReport {
    pub schema_version: String,
    pub report_id: String,
    pub source_run_id: String,
    pub source_manifest_digest: String,
    pub audience: String,
    pub project_context: String,
    pub title: String,
    pub assay: String,
    pub input_root: String,
    pub findings: Vec<ReportFinding>,
    pub metrics: Vec<ReportMetric>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<ReportProfile>,
    pub methods: Vec<VersionedId>,
    pub limitations: Vec<String>,
    pub generated_at: String,
    pub content_digest: String,
}

/// A complete numeric distribution or positional profile, bound to report integrity.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ReportProfile {
    pub id: String,
    pub label: String,
    pub scope: ReportScope,
    pub method: VersionedId,
    pub x_unit: String,
    pub y_unit: String,
    pub definition: String,
    pub points: Vec<ProfilePoint>,
}

/// Exact integer abscissa and observation count with a normalized ordinate.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ProfilePoint {
    pub x: u64,
    pub value: f64,
    pub observations: u64,
}

/// Paths written by [`export_all`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportPaths {
    pub json: PathBuf,
    pub csv: PathBuf,
    pub tsv: PathBuf,
    pub html: PathBuf,
    pub pdf: PathBuf,
}

/// Content provenance for one independently analysed input file.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SourceArtifact {
    pub artifact_id: String,
    pub relative_path: String,
    pub bytes: u64,
    pub sha256: String,
}

/// Encrypted-project snapshot and portable source manifest for a FASTQ run.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct FastqRunResult {
    pub report: CanonicalReport,
    pub sources: Vec<SourceArtifact>,
}

impl FastqRunResult {
    /// Checks both report and source-manifest content digests.
    ///
    /// # Errors
    /// Returns an error for unsupported schemas or modified snapshot content.
    pub fn verify(&self) -> io::Result<()> {
        let manifest = serde_json::to_vec(&self.sources).map_err(invalid_data)?;
        verify_profiles(&self.report, &self.sources)?;
        if self.report.schema_version != "1.0.0"
            || content_digest(&self.report).map_err(invalid_data)? != self.report.content_digest
            || sha256_digest(manifest) != self.report.source_manifest_digest
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "[SEQ-REPORT-001] FASTQ result integrity check failed.",
            ));
        }
        Ok(())
    }
}

/// Publishes five reconciled exports plus their source manifest in a new folder.
/// The folder becomes visible as complete only after all files are written.
///
/// # Errors
/// Returns an error if integrity checks or writing/renaming the staging folder fail.
pub fn export_fastq_run(result: &FastqRunResult, parent: impl AsRef<Path>) -> io::Result<PathBuf> {
    export_fastq_run_with_cancel(result, parent, || false)
}

/// Cancellable export; cancellation prevents publishing the completed folder.
///
/// # Errors
/// Returns the same errors as [`export_fastq_run`], or `Interrupted` on cancellation.
pub fn export_fastq_run_with_cancel<F: FnMut() -> bool>(
    result: &FastqRunResult,
    parent: impl AsRef<Path>,
    mut cancelled: F,
) -> io::Result<PathBuf> {
    result.verify()?;
    if cancelled() {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Export cancelled.",
        ));
    }
    let parent = parent.as_ref();
    if !parent.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Choose an existing export folder.",
        ));
    }
    let id = uuid::Uuid::new_v4();
    let staging = parent.join(format!(".SeqQC-FASTQ-{id}.tmp"));
    let destination = parent.join(format!("SeqQC-FASTQ-{id}"));
    fs::create_dir(&staging)?;
    let written = (|| {
        write_exports(&result.report, &staging, Some(&result.sources))?;
        fs::write(
            staging.join("source-artifacts.json"),
            serde_json::to_vec_pretty(&result.sources).map_err(invalid_data)?,
        )?;
        if cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Export cancelled before publication.",
            ));
        }
        fs::rename(&staging, &destination)?;
        Ok(destination)
    })();
    if written.is_err() {
        let _ = fs::remove_dir_all(staging);
    }
    written
}

/// Encrypted-project snapshot and portable source manifest for a BAM/CRAM run.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct AlignmentRunResult {
    pub report: CanonicalReport,
    pub sources: Vec<SourceArtifact>,
}

impl AlignmentRunResult {
    /// Checks both report and source-manifest content digests.
    ///
    /// # Errors
    /// Returns an error for unsupported schemas or modified snapshot content.
    pub fn verify(&self) -> io::Result<()> {
        let manifest = serde_json::to_vec(&self.sources).map_err(invalid_data)?;
        verify_profiles(&self.report, &self.sources)?;
        if self.report.schema_version != "1.0.0"
            || content_digest(&self.report).map_err(invalid_data)? != self.report.content_digest
            || sha256_digest(manifest) != self.report.source_manifest_digest
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "[SEQ-REPORT-001] BAM/CRAM result integrity check failed.",
            ));
        }
        Ok(())
    }
}

/// Publishes five reconciled exports plus their source manifest in a new folder.
/// The folder becomes visible as complete only after all files are written.
///
/// # Errors
/// Returns an error if integrity checks or writing/renaming the staging folder fail.
pub fn export_alignment_run(
    result: &AlignmentRunResult,
    parent: impl AsRef<Path>,
) -> io::Result<PathBuf> {
    export_alignment_run_with_cancel(result, parent, || false)
}

/// Cancellable export; cancellation prevents publishing the completed folder.
///
/// # Errors
/// Returns the same errors as [`export_alignment_run`], or `Interrupted` on cancellation.
pub fn export_alignment_run_with_cancel<F: FnMut() -> bool>(
    result: &AlignmentRunResult,
    parent: impl AsRef<Path>,
    mut cancelled: F,
) -> io::Result<PathBuf> {
    result.verify()?;
    if cancelled() {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Export cancelled.",
        ));
    }
    let parent = parent.as_ref();
    if !parent.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Choose an existing export folder.",
        ));
    }
    let id = uuid::Uuid::new_v4();
    let staging = parent.join(format!(".SeqQC-Alignment-{id}.tmp"));
    let destination = parent.join(format!("SeqQC-Alignment-{id}"));
    fs::create_dir(&staging)?;
    let written = (|| {
        write_exports(&result.report, &staging, Some(&result.sources))?;
        fs::write(
            staging.join("source-artifacts.json"),
            serde_json::to_vec_pretty(&result.sources).map_err(invalid_data)?,
        )?;
        if cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Export cancelled before publication.",
            ));
        }
        fs::rename(&staging, &destination)?;
        Ok(destination)
    })();
    if written.is_err() {
        let _ = fs::remove_dir_all(staging);
    }
    written
}

/// Writes JSON, CSV, TSV, standalone HTML, and PDF from one report model.
///
/// # Errors
///
/// Returns an I/O or serialization error when the output directory or an
/// export cannot be written.
pub fn export_all(
    report: &CanonicalReport,
    directory: impl AsRef<Path>,
) -> io::Result<ExportPaths> {
    write_exports(report, directory.as_ref(), None)
}

fn write_exports(
    report: &CanonicalReport,
    directory: &Path,
    sources: Option<&[SourceArtifact]>,
) -> io::Result<ExportPaths> {
    fs::create_dir_all(directory)?;
    let paths = ExportPaths {
        json: directory.join("report.json"),
        csv: directory.join("metrics.csv"),
        tsv: directory.join("metrics.tsv"),
        html: directory.join("report.html"),
        pdf: directory.join("report.pdf"),
    };

    let json = serde_json::to_vec_pretty(report).map_err(invalid_data)?;
    fs::write(&paths.json, json)?;
    fs::write(&paths.csv, delimited_metrics(report, ','))?;
    fs::write(&paths.tsv, delimited_metrics(report, '\t'))?;
    fs::write(&paths.html, standalone_html(report))?;
    fs::write(&paths.pdf, simple_pdf(report, sources))?;
    profile_exports::write_tables(report, directory)?;
    Ok(paths)
}

/// Calculates the canonical SHA-256 content digest with the digest field
/// normalized to 64 zeroes, avoiding a self-referential value.
///
/// # Errors
///
/// Returns a serialization error if the report cannot be encoded as JSON.
pub fn content_digest(report: &CanonicalReport) -> Result<String, serde_json::Error> {
    let mut normalized = report.clone();
    normalized.content_digest = format!("sha256:{}", "0".repeat(64));
    let bytes = serde_json::to_vec(&normalized)?;
    Ok(format!("sha256:{:x}", Sha256::digest(bytes)))
}

/// Calculates a prefixed SHA-256 digest for source-manifest evidence.
#[must_use]
pub fn sha256_digest(bytes: impl AsRef<[u8]>) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes.as_ref()))
}

/// Produces a self-contained HTML report with no remote assets or scripts.
#[must_use]
pub fn standalone_html(report: &CanonicalReport) -> String {
    let mut metrics = String::new();
    metrics.push_str(&profile_exports::html(report));
    for metric in &report.metrics {
        let _ = write!(
            metrics,
            "<tr><td><code>{}</code><strong>{}</strong></td><td>{} {}</td><td>{}</td><td>{}</td></tr>",
            escape_html(&metric.id),
            escape_html(&metric.label),
            metric.value,
            escape_html(&metric.unit),
            escape_html(metric.status.label()),
            escape_html(&metric.explanation)
        );
    }
    let mut findings = String::new();
    for finding in &report.findings {
        let _ = write!(
            findings,
            "<article><span>{}</span><h3>{}</h3><p>{}</p><small>Next: {}</small></article>",
            escape_html(finding.status.label()),
            escape_html(&finding.title),
            escape_html(&finding.observation),
            escape_html(&finding.next_action)
        );
    }
    let mut limitations = String::new();
    for item in &report.limitations {
        let _ = write!(limitations, "<li>{}</li>", escape_html(item));
    }

    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:\"><title>{title}</title><style>{styles}</style></head><body><header><small>SEQQC STUDIO · STANDALONE REPORT</small><h1>{title}</h1><p>{assay} · {root}</p></header><main><section><h2>Findings</h2><div class=\"findings\">{findings}</div></section><section><h2>Metrics</h2><table><thead><tr><th>Metric</th><th>Value</th><th>Interpretation</th><th>Explanation</th></tr></thead><tbody>{metrics}</tbody></table></section><section><h2>Limitations</h2><ul>{limitations}</ul></section></main><footer>Generated {generated} · Schema {schema} · {report_id}</footer></body></html>",
        title = escape_html(&report.title),
        assay = escape_html(&report.assay),
        root = escape_html(&report.input_root),
        generated = escape_html(&report.generated_at),
        schema = escape_html(&report.schema_version),
        report_id = escape_html(&report.report_id),
        styles = HTML_STYLES,
    )
}

fn delimited_metrics(report: &CanonicalReport, delimiter: char) -> String {
    let mut output = String::new();
    let separator = delimiter.to_string();
    let _ = writeln!(
        output,
        "metric_id{delimiter}label{delimiter}value{delimiter}unit{delimiter}status{delimiter}explanation"
    );
    for metric in &report.metrics {
        let fields = [
            metric.id.clone(),
            metric.label.clone(),
            metric.value.to_string(),
            metric.unit.clone(),
            metric.status.label().to_owned(),
            metric.explanation.clone(),
        ];
        let row = fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                let safe = if index != 2 && field.trim_start().starts_with(['=', '+', '-', '@']) {
                    format!("'{field}")
                } else {
                    field.clone()
                };
                quote_delimited(&safe, delimiter)
            })
            .collect::<Vec<_>>()
            .join(&separator);
        let _ = writeln!(output, "{row}");
    }
    output
}

fn quote_delimited(value: &str, delimiter: char) -> String {
    if value.contains([delimiter, '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

fn simple_pdf(report: &CanonicalReport, sources: Option<&[SourceArtifact]>) -> Vec<u8> {
    if report
        .methods
        .iter()
        .any(|method| method.id == "seqqc.alignment-flags")
    {
        return fastq_pdf::render_alignment(report, sources);
    }
    if !report.metrics.is_empty()
        && report
            .metrics
            .iter()
            .all(|metric| metric.method.id == "seqqc.fastq-descriptive-phred33")
    {
        return fastq_pdf::render(report, sources);
    }
    let mut lines = vec![
        "SeqQC Studio - Standalone QC Report".to_owned(),
        report.title.clone(),
        format!("Assay: {}", report.assay),
        format!("Input: {}", report.input_root),
        format!("Generated: {}", report.generated_at),
        format!("Report: {}", report.report_id),
        format!("Content digest: {}", report.content_digest),
        "Non-ASCII text is represented with Unicode escape sequences.".to_owned(),
        String::new(),
        "Metrics".to_owned(),
    ];
    lines.extend(report.metrics.iter().map(|metric| {
        format!(
            "{} | {}: {} {} - {}",
            metric.id,
            metric.label,
            metric.value,
            metric.unit,
            metric.status.label()
        )
    }));
    lines.push(String::new());
    lines.push("Findings".to_owned());
    for finding in &report.findings {
        lines.push(format!("{} - {}", finding.status.label(), finding.title));
        lines.push(finding.observation.clone());
        lines.push(format!("Next: {}", finding.next_action));
    }
    lines.push(String::new());
    lines.push("Methods".to_owned());
    lines.extend(
        report
            .methods
            .iter()
            .map(|method| format!("{} {}", method.id, method.version)),
    );
    lines.push(String::new());
    lines.push("Limitations".to_owned());
    lines.extend(report.limitations.iter().cloned());
    let wrapped = wrapped_pdf_lines(&lines);
    let pages = wrapped.chunks(58).collect::<Vec<_>>();
    let kids = (0..pages.len())
        .map(|index| format!("{} 0 R", 4 + index * 2))
        .collect::<Vec<_>>()
        .join(" ");
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>".to_owned(),
    ];
    for (index, page) in pages.iter().enumerate() {
        let mut stream = String::from("BT /F1 10 Tf 48 794 Td 12 TL ");
        for line in *page {
            let _ = write!(stream, "({}) Tj T* ", ascii_pdf_text(line));
        }
        let _ = write!(
            stream,
            "ET BT /F1 9 Tf 48 30 Td (Page {} of {}) Tj ET",
            index + 1,
            pages.len()
        );
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>", 5 + index * 2));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ));
    }
    encode_pdf(&objects)
}

fn wrapped_pdf_lines(lines: &[String]) -> Vec<String> {
    let mut wrapped = Vec::new();
    for line in lines {
        let ascii = line
            .chars()
            .map(|character| {
                if character.is_ascii_graphic() || character == ' ' {
                    character.to_string()
                } else {
                    character.escape_default().to_string()
                }
            })
            .collect::<String>();
        let mut remaining = ascii.as_str();
        while remaining.len() > 82 {
            // The string above contains only ASCII; every byte is a boundary.
            let at = remaining[..82]
                .rfind(' ')
                .filter(|&at| at > 0)
                .unwrap_or(82);
            wrapped.push(remaining[..at].to_owned());
            remaining = remaining[at..].trim_start_matches(' ');
        }
        wrapped.push(remaining.to_owned());
    }
    wrapped
}

fn encode_pdf(objects: &[String]) -> Vec<u8> {
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0];
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
    }
    let xref_offset = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

fn ascii_pdf_text(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn invalid_data(error: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

const HTML_STYLES: &str = "body{margin:0;background:#07131a;color:#e7f5f4;font:14px system-ui,sans-serif}header,main,footer{max-width:1100px;margin:auto;padding:32px}header{background:linear-gradient(120deg,#0e2029,#0b3938);border-radius:0 0 24px 24px}small{color:#83f6e2}h1{font-size:36px;margin:8px 0}h2{margin-top:36px}.findings{display:grid;grid-template-columns:repeat(auto-fit,minmax(230px,1fr));gap:14px}.findings article,table{background:#0e2029;border:1px solid #24404a;border-radius:12px}.findings article{padding:18px}.findings span{color:#66ead6;font-size:11px;text-transform:uppercase}.findings h3{margin:8px 0}.findings p{color:#a9bdc1}table{width:100%;border-collapse:collapse;overflow:hidden}th,td{padding:12px;border-bottom:1px solid #24404a;text-align:left}code,strong{display:block}code{color:#83f6e2;font-size:10px}footer{color:#8ea8ae;font-size:11px}@media print{body{background:white;color:#102631}header,.findings article,table{background:white}}";

impl fmt::Display for EvidenceStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.label())
    }
}

fn verify_profiles(report: &CanonicalReport, sources: &[SourceArtifact]) -> io::Result<()> {
    for profile in &report.profiles {
        if !sources
            .iter()
            .any(|source| source.artifact_id == profile.scope.id)
            || !report.methods.contains(&profile.method)
            || profile.points.iter().any(|point| !point.value.is_finite())
            || profile.points.windows(2).any(|pair| pair[0].x >= pair[1].x)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid profile scope, method, values or ordering",
            ));
        }
    }
    Ok(())
}
