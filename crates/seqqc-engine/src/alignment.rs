//! Full-file alignment flag metrics; no alignment or duplicate detection is performed.

use std::path::{Component, PathBuf};
use std::{fs, io};

use seqqc_formats::alignment_qc::{AlignmentQc, METHOD_VERSION, analyze};
use seqqc_reporting::{
    AlignmentRunResult, CanonicalReport, EvidenceStatus, ReportMetric, ReportScope, SourceArtifact,
    VersionedId, content_digest, sha256_digest,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

/// Initial run-size bound; larger cohorts can be submitted as separate runs.
pub const MAX_FILES_PER_RUN: usize = 256;

/// Discovery snapshot used to detect changed inputs before reading them.
#[derive(Clone, Debug)]
pub struct AlignmentInput {
    pub relative_path: PathBuf,
    pub expected_bytes: u64,
}

/// Immutable project settings captured before a background run starts.
#[derive(Clone, Debug)]
pub struct AlignmentRunRequest {
    pub root: PathBuf,
    pub inputs: Vec<AlignmentInput>,
    pub reference_fasta: Option<PathBuf>,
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
    request: &AlignmentRunRequest,
    cancelled: F,
    mut progress: P,
) -> io::Result<AlignmentRunResult>
where
    F: Fn() -> bool,
    P: FnMut(usize, usize),
{
    if request.inputs.is_empty() || request.inputs.len() > MAX_FILES_PER_RUN {
        return Err(invalid(
            "[SEQ-RUN-001] Select between 1 and 256 BAM/CRAM files per run.",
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
                "[SEQ-RUN-003] BAM/CRAM run cancelled.",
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
        let summary =
            analyze(&path, request.reference_fasta.as_deref(), &cancelled).map_err(|error| {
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
        crate::detail_report::alignment(&mut report, &artifact, &summary)?;
        sources.push(artifact);
    }
    if cancelled() {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "[SEQ-RUN-003] BAM/CRAM run cancelled.",
        ));
    }
    report.source_manifest_digest =
        sha256_digest(serde_json::to_vec(&sources).map_err(io::Error::other)?);
    report.content_digest = content_digest(&report).map_err(io::Error::other)?;
    let result = AlignmentRunResult { report, sources };
    result.verify()?;
    progress(request.inputs.len(), request.inputs.len());
    Ok(result)
}

#[allow(clippy::too_many_lines)] // Keep scientific count and denominator definitions together for review.
fn append_metrics(
    report: &mut CanonicalReport,
    artifact: &SourceArtifact,
    evidence: &AlignmentQc,
    method: &VersionedId,
) -> io::Result<()> {
    let scope = ReportScope {
        kind: "artifact".to_owned(),
        id: artifact.artifact_id.clone(),
    };
    let mut values = Vec::new();
    for (id, label, count) in [
        (
            "alignment.records.total",
            "Alignment records",
            evidence.records,
        ),
        (
            "alignment.reads.primary",
            "Primary records",
            evidence.primary,
        ),
        (
            "alignment.records.primary_mapped",
            "Mapped primary records",
            evidence.primary_mapped,
        ),
        (
            "alignment.records.primary_unmapped",
            "Unmapped primary records",
            evidence.primary_unmapped,
        ),
        (
            "alignment.records.primary_paired",
            "Multi-segment primary records",
            evidence.primary_paired,
        ),
        (
            "alignment.records.secondary",
            "Secondary-flagged records",
            evidence.secondary,
        ),
        (
            "alignment.records.supplementary",
            "Supplementary-flagged records",
            evidence.supplementary,
        ),
    ] {
        values.push((
            id,
            label,
            Some(exact(count)?),
            "integer",
            "record",
            format!("Exact full-stream record count: {count}."),
        ));
    }
    for (id, label, numerator, denominator, definition) in [
        (
            "alignment.mapped.fraction",
            "Mapped fraction (primary)",
            evidence.primary_mapped,
            evidence.primary,
            "Mapped primary records / all primary records",
        ),
        (
            "alignment.unmapped.fraction",
            "Unmapped fraction (primary)",
            evidence.primary_unmapped,
            evidence.primary,
            "Unmapped primary records / all primary records",
        ),
        (
            "alignment.reads.secondary_fraction",
            "Secondary fraction (all records)",
            evidence.secondary,
            evidence.records,
            "Secondary-flagged records / all records; may overlap supplementary",
        ),
        (
            "alignment.reads.supplementary_fraction",
            "Supplementary fraction (all records)",
            evidence.supplementary,
            evidence.records,
            "Supplementary-flagged records / all records; may overlap secondary",
        ),
        (
            "alignment.proper_pair.fraction",
            "Proper-pair flag fraction (multi-segment primary)",
            evidence.primary_proper_pair,
            evidence.primary_paired,
            "Primary multi-segment records with proper-pair flag and both segment/mate mapped / all primary multi-segment records",
        ),
        (
            "alignment.singleton.fraction",
            "Singleton flag fraction (multi-segment primary)",
            evidence.primary_singleton,
            evidence.primary_paired,
            "Mapped primary multi-segment records with unmapped mate flag / all primary multi-segment records",
        ),
        (
            "alignment.duplicate.fraction",
            "Duplicate-flag fraction (primary)",
            evidence.primary_duplicates,
            evidence.primary,
            "Duplicate-flagged primary records / all primary records; supplied flags, not duplicate detection",
        ),
        (
            "alignment.qc_fail.fraction",
            "Vendor-QC-failure flag fraction (primary)",
            evidence.primary_qc_fail,
            evidence.primary,
            "Vendor-QC-failure-flagged primary records / all primary records",
        ),
    ] {
        values.push((
            id,
            label,
            fraction(numerator, denominator)?,
            "number",
            "fraction",
            format!("{definition}. Numerator {numerator}; denominator {denominator}."),
        ));
    }
    for (id, label, value, kind, unit, definition) in values {
        let Some(value) = value else {
            report.limitations.push(format!(
                "{}: {id} unavailable because its denominator is zero.",
                artifact.relative_path
            ));
            continue;
        };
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
                "{definition} No assay-specific acceptance classification was applied."
            ),
        });
    }
    if evidence.records == 0 {
        report.limitations.push(format!("{} contains no alignment records; header parsing succeeded but biological completeness was not evaluated.",artifact.relative_path));
    }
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

fn new_report(
    request: &AlignmentRunRequest,
    root: &std::path::Path,
) -> io::Result<CanonicalReport> {
    let input_root = root
        .to_str()
        .ok_or_else(|| invalid("[SEQ-RUN-007] Input folder cannot be represented as Unicode."))?;
    let generated = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(io::Error::other)?;
    let method = VersionedId {
        id: "seqqc.alignment-flags".to_owned(),
        version: METHOD_VERSION.to_owned(),
    };
    let report = CanonicalReport {
        schema_version: "1.0.0".to_owned(), report_id: uuid(), source_run_id: uuid(),
        source_manifest_digest: String::new(), audience: "guided".to_owned(),
        project_context: request.project_context.clone(), title: "BAM/CRAM descriptive QC".to_owned(),
        assay: request.assay.clone(), input_root: input_root.to_owned(),
        findings: Vec::new(), metrics: Vec::new(), profiles: Vec::new(), methods: vec![method.clone(), VersionedId { id:"noodles".to_owned(),version:seqqc_formats::NOODLES_VERSION.to_owned() }],
        limitations: vec![
            "Counts are alignment records, not unique templates or confirmed samples. Primary excludes secondary and supplementary flags.".to_owned(),
            "Mapped/unmapped, duplicate-flag and vendor-QC-failure fractions use all primary records. Pairing fractions use primary records flagged as multi-segment.".to_owned(),
            "Duplicate flags are counted as supplied. MAPQ 255 is unavailable, not high quality. Insert sizes use eligible first-segment TLEN. Coverage filters and header territory are declared with each measurement. No duplicate detection, optical-duplicate inference or assay acceptance interpretation is performed.".to_owned(),
            "Secondary and supplementary fractions use all records and may overlap. Proper-pair counts additionally require both segment and mate to be flagged mapped.".to_owned(),
            "Full-stream parser acceptance is not a complete SAM conformance or reference-identity audit. A CRAM reference, if needed, must be local and indexed; its identity is not independently verified.".to_owned(),
            "Zero denominators produce unavailable values, never fabricated zeroes. All results remain investigational without biological pass/fail thresholds.".to_owned(),
        ], generated_at: generated.clone(), content_digest: String::new(),
    };
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_denominators_are_unavailable() {
        let request = AlignmentRunRequest {
            root: PathBuf::from("/synthetic"),
            inputs: vec![],
            reference_fasta: None,
            assay: "WGS".to_owned(),
            project_context: "human_research".to_owned(),
        };
        let mut report = new_report(&request, &request.root).unwrap();
        let method = report.methods[0].clone();
        let source = SourceArtifact {
            artifact_id: uuid(),
            relative_path: "synthetic.bam".to_owned(),
            bytes: 0,
            sha256: sha256_digest([]),
        };
        append_metrics(&mut report, &source, &AlignmentQc::default(), &method).unwrap();
        assert_eq!(report.metrics.len(), 7);
        assert!(
            report
                .metrics
                .iter()
                .all(|m| m.value_type == "integer" && m.value == 0.0)
        );
        assert_eq!(
            report
                .limitations
                .iter()
                .filter(|v| v.contains("denominator is zero"))
                .count(),
            8
        );
    }
}
