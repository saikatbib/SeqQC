use crate::{CanonicalReport, ReportMetric, ReportScope};

/// Per-file overview values derived solely from the canonical metric model.
/// Missing measurements remain absent, including zero-denominator fractions.
#[derive(Clone, Debug, PartialEq)]
pub struct FastqOverviewRow {
    pub scope: ReportScope,
    pub filename: String,
    pub reads: Option<f64>,
    pub bases: Option<f64>,
    pub mean_length: Option<f64>,
    pub q20: Option<f64>,
    pub q30: Option<f64>,
    pub gc: Option<f64>,
    pub n: Option<f64>,
}

/// Lists FASTQ artifacts in report order without inferring sample or mate identity.
#[must_use]
pub fn fastq_overview(report: &CanonicalReport) -> Vec<FastqOverviewRow> {
    let metrics = report
        .metrics
        .iter()
        .filter(|metric| metric.method.id == "seqqc.fastq-descriptive-phred33")
        .collect::<Vec<_>>();
    let mut rows = Vec::<FastqOverviewRow>::new();
    for metric in &metrics {
        if rows.iter().any(|row| row.scope == metric.scope) {
            continue;
        }
        let value = |id: &str| {
            metrics
                .iter()
                .find(|candidate| candidate.scope == metric.scope && candidate.id == id)
                .map(|candidate| candidate.value)
        };
        rows.push(FastqOverviewRow {
            scope: metric.scope.clone(),
            filename: filename(metric).to_owned(),
            reads: value("fastq.reads.total"),
            bases: value("fastq.bases.total"),
            mean_length: value("fastq.read_length.mean"),
            q20: value("fastq.quality.q20_base_fraction"),
            q30: value("fastq.quality.q30_base_fraction"),
            gc: value("fastq.gc.fraction"),
            n: value("fastq.base.n_fraction"),
        });
    }
    rows
}

fn filename(metric: &ReportMetric) -> &str {
    metric
        .label
        .rsplit_once(" · ")
        .map_or(&metric.label, |(filename, _)| filename)
}
