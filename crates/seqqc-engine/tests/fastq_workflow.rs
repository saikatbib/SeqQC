#![allow(linker_messages)]

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use seqqc_engine::fastq::{FastqInput, FastqRunRequest, run};
use seqqc_reporting::{EvidenceStatus, export_fastq_run, export_fastq_run_with_cancel};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "seqqc-fastq-run-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn request(&self, name: &str, bytes: &[u8]) -> FastqRunRequest {
        fs::write(self.0.join(name), bytes).unwrap();
        FastqRunRequest {
            root: self.0.clone(),
            inputs: vec![FastqInput {
                relative_path: PathBuf::from(name),
                expected_bytes: bytes.len() as u64,
            }],
            assay: "WGS".to_owned(),
            project_context: "human_research".to_owned(),
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn value(result: &seqqc_reporting::FastqRunResult, id: &str) -> Option<f64> {
    result
        .report
        .metrics
        .iter()
        .find(|metric| metric.id == id)
        .map(|metric| metric.value)
}

#[test]
fn hand_derived_values_export_from_one_verified_model() {
    let fixture = Fixture::new();
    let request = fixture.request("=1+1.fastq", b"@a\nACGTN\n+\n!5?I~\n@b\nNN\n+\n!!\n");
    let result = run(&request, || false, |_, _| {}).unwrap();
    assert_eq!(value(&result, "fastq.reads.total"), Some(2.0));
    assert_eq!(value(&result, "fastq.bases.total"), Some(7.0));
    assert_eq!(value(&result, "fastq.read_length.mean"), Some(3.5));
    assert_eq!(value(&result, "fastq.gc.fraction"), Some(0.5));
    assert_eq!(value(&result, "fastq.base.n_fraction"), Some(3.0 / 7.0));
    assert_eq!(
        value(&result, "fastq.quality.q20_base_fraction"),
        Some(4.0 / 7.0)
    );
    assert_eq!(
        value(&result, "fastq.quality.q30_base_fraction"),
        Some(3.0 / 7.0)
    );
    assert!(
        result
            .report
            .metrics
            .iter()
            .all(|metric| metric.status == EvidenceStatus::NotEvaluated)
    );
    result.verify().unwrap();
    let output = export_fastq_run(&result, &fixture.0).unwrap();
    let json: seqqc_reporting::CanonicalReport =
        serde_json::from_slice(&fs::read(output.join("report.json")).unwrap()).unwrap();
    assert_eq!(json, result.report);
    let csv = fs::read_to_string(output.join("metrics.csv")).unwrap();
    let tsv = fs::read_to_string(output.join("metrics.tsv")).unwrap();
    let html = fs::read_to_string(output.join("report.html")).unwrap();
    let pdf = fs::read(output.join("report.pdf")).unwrap();
    let pdf_text = String::from_utf8_lossy(&pdf);
    assert!(pdf_text.contains("/F (report.json)"));
    assert!(pdf_text.contains("/F (source-artifacts.json)"));
    assert!(pdf_text.contains(&serde_json::to_string_pretty(&result.report).unwrap()));
    assert!(pdf_text.contains(&serde_json::to_string_pretty(&result.sources).unwrap()));
    assert!(csv.contains("'=1+1.fastq"));
    assert!(tsv.contains("'=1+1.fastq"));
    for metric in &result.report.metrics {
        assert!(csv.contains(&metric.id));
        assert!(html.contains(&metric.id));
        assert!(String::from_utf8_lossy(&pdf).contains(&metric.id));
    }
    assert!(output.join("source-artifacts.json").is_file());
    assert!(!fs::read_dir(&fixture.0).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".tmp")
    }));
}

#[test]
fn missing_denominators_are_omitted_instead_of_fabricated_zeroes() {
    let fixture = Fixture::new();
    let all_n = run(
        &fixture.request("n.fastq", b"@a\nNN\n+\n!!\n"),
        || false,
        |_, _| {},
    )
    .unwrap();
    assert_eq!(value(&all_n, "fastq.gc.fraction"), None);
    assert_eq!(value(&all_n, "fastq.base.n_fraction"), Some(1.0));
    let empty = run(&fixture.request("empty.fastq", b""), || false, |_, _| {}).unwrap();
    assert_eq!(value(&empty, "fastq.reads.total"), Some(0.0));
    assert_eq!(value(&empty, "fastq.quality.q30_base_fraction"), None);
    assert_eq!(value(&empty, "fastq.read_length.minimum"), None);
    assert_eq!(empty.report.findings[0].status, EvidenceStatus::NeedsReview);
    assert!(
        empty
            .report
            .metrics
            .iter()
            .all(|metric| metric.value.is_finite())
    );
}

#[test]
fn failed_changed_duplicate_and_escaping_inputs_abort_the_run() {
    let fixture = Fixture::new();
    let request = fixture.request("good.fastq", b"@a\nAC\n+\nII\n");
    let mut changed = request.clone();
    changed.inputs[0].expected_bytes += 1;
    assert!(run(&changed, || false, |_, _| {}).is_err());
    let mut duplicate = request.clone();
    duplicate.inputs.push(request.inputs[0].clone());
    assert!(run(&duplicate, || false, |_, _| {}).is_err());
    let mut escape = request.clone();
    escape.inputs[0].relative_path = Path::new("..").join("escape.fastq");
    assert!(run(&escape, || false, |_, _| {}).is_err());
    let bad = fixture.request("bad.fastq", b"@a\nAC\n+\nI\n");
    let mut mixed = request.clone();
    mixed.inputs.extend(bad.inputs);
    assert!(run(&mixed, || false, |_, _| {}).is_err());
    assert_eq!(
        run(&request, || true, |_, _| {}).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn tampering_and_cancelled_export_do_not_publish_results() {
    let fixture = Fixture::new();
    let result = run(
        &fixture.request("good.fastq", b"@a\nAC\n+\nII\n"),
        || false,
        |_, _| {},
    )
    .unwrap();
    let mut changed = result.clone();
    changed.report.metrics[0].value += 1.0;
    assert!(changed.verify().is_err());
    let mut changed = result.clone();
    changed.sources[0].relative_path = "other.fastq".to_owned();
    assert!(changed.verify().is_err());
    let polls = std::cell::Cell::new(0_u8);
    assert!(
        export_fastq_run_with_cancel(&result, &fixture.0, || {
            polls.set(polls.get() + 1);
            polls.get() > 1
        })
        .is_err()
    );
    assert!(
        !fs::read_dir(&fixture.0)
            .unwrap()
            .any(|entry| entry.unwrap().path().is_dir())
    );
}
