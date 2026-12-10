//! Full-file FASTQ descriptive runs; filename pairing never implies sample identity.

use std::path::{Component, PathBuf};
use std::{fs, io};

use seqqc_formats::fastq_qc::{FastqQc, METHOD_VERSION, analyze_phred33};
use seqqc_reporting::{
    CanonicalReport, EvidenceStatus, FastqRunResult, ReportFinding, ReportMetric, ReportScope,
    SourceArtifact, VersionedId, content_digest, sha256_digest,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

/// Initial run-size bound; larger cohorts can be submitted as separate runs.
pub const MAX_FILES_PER_RUN: usize = 256;

/// Discovery snapshot used to detect changed inputs before reading them.
#[derive(Clone, Debug)]
pub struct FastqInput {
    pub relative_path: PathBuf,
    pub expected_bytes: u64,
}

/// Immutable project settings captured before a background run starts.
#[derive(Clone, Debug)]
pub struct FastqRunRequest {
    pub root: PathBuf,
    pub inputs: Vec<FastqInput>,
    pub assay: String,
    pub project_context: String,
}

/// Analyses every requested file before returning a complete, digest-bound result.
/// No partial result is returned on cancellation or any failed input.
///
/// # Errors
/// Returns an error for invalid settings/paths, changed files, parser failures,
/// cancellation, or counts that cannot be represented exactly by the report model.
pub fn run<F, P>(
    request: &FastqRunRequest,
    cancelled: F,
    mut progress: P,
) -> io::Result<FastqRunResult>
where
    F: Fn() -> bool,
    P: FnMut(usize, usize),
{
    if request.inputs.is_empty() || request.inputs.len() > MAX_FILES_PER_RUN {
        return Err(invalid(
            "[SEQ-RUN-001] Select between 1 and 256 FASTQ files per run.",
        ));
    }
    if !matches!(request.assay.as_str(), "WGS" | "WES" | "Bulk RNA-seq")
        || !matches!(
            request.project_context.as_str(),
            "human_clinical" | "human_research" | "preclinical" | "other" | "unspecified"
        )
    {
        return Err(invalid(
            "[SEQ-RUN-002] Unsupported project assay or context.",
        ));
    }
    let root = fs::canonicalize(&request.root)?;
    let mut report = new_report(request, &root)?;
    let method = report.methods[0].clone();
    let mut sources = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (index, input) in request.inputs.iter().enumerate() {
        if cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "[SEQ-RUN-003] FASTQ run cancelled.",
            ));
        }
        if input
            .relative_path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
            || input.relative_path.as_os_str().is_empty()
        {
            return Err(invalid(
                "[SEQ-RUN-004] Input paths must be relative descendants of the selected folder.",
            ));
        }
        let relative_path = input.relative_path.to_str().ok_or_else(|| {
            invalid("[SEQ-RUN-007] Input filename cannot be represented as Unicode.")
        })?;
        let path = root.join(&input.relative_path);
        let canonical = fs::canonicalize(&path)?;
        if !canonical.starts_with(&root) || !seen.insert(canonical) {
            return Err(invalid(
                "[SEQ-RUN-005] Input is outside the selected folder or is duplicated.",
            ));
        }
        if fs::metadata(&path)?.len() != input.expected_bytes {
            return Err(invalid(
                "[SEQ-RUN-006] Input size changed since discovery; rescan before analysis.",
            ));
        }
        progress(index, request.inputs.len());
        let summary = analyze_phred33(&path, &cancelled).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("{}: {error}", input.relative_path.display()),
            )
        })?;
        if summary.source_bytes != input.expected_bytes {
            return Err(invalid("[SEQ-RUN-006] Input changed since discovery."));
        }
        let artifact = SourceArtifact {
            artifact_id: uuid(),
            relative_path: relative_path.to_owned(),
            bytes: summary.source_bytes,
            sha256: summary.source_sha256.clone(),
        };
        append_metrics(&mut report, &artifact, &summary, &method)?;
        crate::detail_report::fastq(&mut report, &artifact, &summary)?;
        sources.push(artifact);
    }
    if cancelled() {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "[SEQ-RUN-003] FASTQ run cancelled.",
        ));
    }
    report.source_manifest_digest =
        sha256_digest(serde_json::to_vec(&sources).map_err(io::Error::other)?);
    report.content_digest = content_digest(&report).map_err(io::Error::other)?;
    let result = FastqRunResult { report, sources };
    result.verify()?;
    progress(request.inputs.len(), request.inputs.len());
    Ok(result)
}

#[allow(clippy::too_many_lines)] // Keep metric definitions and denominator explanations together for scientific review.
fn append_metrics(
    report: &mut CanonicalReport,
    artifact: &SourceArtifact,
    evidence: &FastqQc,
    method: &VersionedId,
) -> io::Result<()> {
    let scope = ReportScope {
        kind: "artifact".to_owned(),
        id: artifact.artifact_id.clone(),
    };
    let mut values = vec![
        (
            "fastq.reads.total",
            "Reads",
            Some(exact(evidence.reads)?),
            "integer",
            "read",
            "Complete record count.",
        ),
        (
            "fastq.bases.total",
            "Base positions",
            Some(exact(evidence.bases)?),
            "integer",
            "base",
            "All sequence positions, including N and other accepted IUPAC ambiguities.",
        ),
        (
            "fastq.read_length.minimum",
            "Minimum read length",
            evidence
                .minimum_length
                .map(|value| exact(value as u64))
                .transpose()?,
            "integer",
            "base",
            "Minimum length across complete records, including empty reads.",
        ),
        (
            "fastq.read_length.maximum",
            "Maximum read length",
            evidence
                .maximum_length
                .map(|value| exact(value as u64))
                .transpose()?,
            "integer",
            "base",
            "Maximum length across complete records.",
        ),
        (
            "fastq.read_length.mean",
            "Mean read length",
            fraction(evidence.bases, evidence.reads)?,
            "number",
            "base",
            "Total sequence positions divided by read count.",
        ),
        (
            "fastq.empty_read.fraction",
            "Empty reads",
            fraction(evidence.empty_reads, evidence.reads)?,
            "number",
            "fraction",
            "Zero-length sequence records divided by all records.",
        ),
        (
            "fastq.quality.q20_base_fraction",
            "Q20 bases",
            fraction(evidence.q20_bases, evidence.bases)?,
            "number",
            "fraction",
            "Quality scores at least 20 divided by all sequence positions; declared Phred+33.",
        ),
        (
            "fastq.quality.q30_base_fraction",
            "Q30 bases",
            fraction(evidence.q30_bases, evidence.bases)?,
            "number",
            "fraction",
            "Quality scores at least 30 divided by all sequence positions; declared Phred+33.",
        ),
        (
            "fastq.gc.fraction",
            "GC fraction",
            fraction(
                evidence.base_counts[1] + evidence.base_counts[2],
                evidence.called_bases(),
            )?,
            "number",
            "fraction",
            "G+C divided by A+C+G+T; ambiguity codes are excluded from the denominator.",
        ),
        (
            "fastq.base.n_fraction",
            "N fraction",
            fraction(evidence.base_counts[4], evidence.bases)?,
            "number",
            "fraction",
            "N positions divided by all sequence positions.",
        ),
    ];
    for (index, (id, label)) in [
        ("fastq.base.a_fraction", "A fraction"),
        ("fastq.base.c_fraction", "C fraction"),
        ("fastq.base.g_fraction", "G fraction"),
        ("fastq.base.t_fraction", "T fraction"),
    ]
    .into_iter()
    .enumerate()
    {
        values.push((
            id,
            label,
            fraction(evidence.base_counts[index], evidence.called_bases())?,
            "number",
            "fraction",
            "This base divided by A+C+G+T; ambiguity codes are excluded.",
        ));
    }
    for (id, label, value, kind, unit, definition) in values {
        if let Some(value) = value {
            report.metrics.push(ReportMetric {
                schema_version: "1.0.0".to_owned(),
                id: id.to_owned(),
                scope: scope.clone(),
                label: format!("{} · {label}", artifact.relative_path),
                value,
                value_type: kind.to_owned(),
                unit: unit.to_owned(),
                method: method.clone(),
                source_artifact_ids: vec![artifact.artifact_id.clone()],
                applicability: "applicable".to_owned(),
                quality: "investigational".to_owned(),
                computed_at: report.generated_at.clone(),
                status: EvidenceStatus::NotEvaluated,
                explanation: format!(
                    "{definition} Value calculated; assay-specific interpretation not evaluated."
                ),
            });
        } else {
            report.limitations.push(format!(
                "{}: {id} not evaluated because its denominator is zero or no reads exist.",
                artifact.relative_path
            ));
        }
    }
    report.findings.push(ReportFinding {
        schema_version: "1.0.0".to_owned(), finding_id: uuid(), rule: VersionedId { id: "seqqc.fastq-observation-only".to_owned(), version: METHOD_VERSION.to_owned() },
        scope, title: format!("{} · {}", artifact.relative_path, if evidence.reads == 0 || evidence.empty_reads > 0 { "Empty input or reads need review" } else { "Descriptive metrics calculated" }),
        status: if evidence.reads == 0 || evidence.empty_reads > 0 { EvidenceStatus::NeedsReview } else { EvidenceStatus::NotEvaluated },
        severity: u8::from(evidence.reads == 0 || evidence.empty_reads > 0), metric_ids: vec!["fastq.reads.total".to_owned(), "fastq.bases.total".to_owned()],
        threshold_source: VersionedId { id: "seqqc.operational-input-integrity".to_owned(), version: METHOD_VERSION.to_owned() }, evidence_quality: "investigational".to_owned(),
        content_key: "finding.fastq.descriptive_only".to_owned(), content_version: "1.0.0".to_owned(), generated_at: report.generated_at.clone(),
        observation: format!("{} complete records, {} sequence positions. Phred+33 is an operator declaration. No biological pass/fail classification was applied.", evidence.reads, evidence.bases),
        next_action: "Review the declared encoding, input mapping, assay context, and method limitations.".to_owned(),
    });
    Ok(())
}

fn fraction(numerator: u64, denominator: u64) -> io::Result<Option<f64>> {
    if denominator == 0 {
        Ok(None)
    } else {
        Ok(Some(exact(numerator)? / exact(denominator)?))
    }
}

#[allow(clippy::cast_precision_loss)] // Guard establishes exact IEEE-754 integer representation.
fn exact(value: u64) -> io::Result<f64> {
    if value > (1_u64 << 53) {
        Err(invalid(
            "[SEQ-RUN-007] Count exceeds the report model's exact integer range.",
        ))
    } else {
        Ok(value as f64)
    }
}

fn uuid() -> String {
    Uuid::new_v4().to_string()
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn new_report(request: &FastqRunRequest, root: &std::path::Path) -> io::Result<CanonicalReport> {
    let input_root = root
        .to_str()
        .ok_or_else(|| invalid("[SEQ-RUN-007] Input folder cannot be represented as Unicode."))?;
    let generated = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(io::Error::other)?;
    let method = VersionedId {
        id: "seqqc.fastq-descriptive-phred33".to_owned(),
        version: METHOD_VERSION.to_owned(),
    };
    let report = CanonicalReport {
        schema_version: "1.0.0".to_owned(), report_id: uuid(), source_run_id: uuid(),
        source_manifest_digest: String::new(), audience: "guided".to_owned(),
        project_context: request.project_context.clone(), title: "FASTQ descriptive QC".to_owned(),
        assay: request.assay.clone(), input_root: input_root.to_owned(),
        findings: Vec::new(), metrics: Vec::new(), profiles: Vec::new(), methods: vec![method.clone()],
        limitations: vec![
            "Full-stream, four-line FASTQ only; Phred+33 was declared by the operator, not inferred from ASCII ranges.".to_owned(),
            "Per-file evidence only: proposed sample names, mate identity, lane merging and pair concordance are not confirmed.".to_owned(),
            "Descriptive values are investigational. Assay-specific biological interpretation and acceptance thresholds are not evaluated.".to_owned(),
            "Adapter motifs use a named exact 12-mer panel, not chemistry inference or trimming. Sequence redundancy is orientation-sensitive and cannot identify PCR duplicates. Per-cycle positions after 4096 are pooled; alignment QC and cohort interpretation remain separate.".to_owned(),
            "Zero-denominator values are omitted, not reported as zero. Input lines are limited to 1 MiB; metadata-change checks are not filesystem snapshots.".to_owned(),
        ], generated_at: generated.clone(), content_digest: String::new(),
    };
    Ok(report)
}
