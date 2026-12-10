#![allow(clippy::float_cmp)] // Fixtures use exactly representable integers and halves.
use seqqc_engine::alignment::{AlignmentInput, AlignmentRunRequest, run};
use seqqc_reporting::{EvidenceStatus, export_alignment_run, export_alignment_run_with_cancel};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn request() -> AlignmentRunRequest {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/synthetic/tiny-formats")
        .canonicalize()
        .unwrap();
    AlignmentRunRequest {
        inputs: ["tiny.bam", "tiny.cram"]
            .iter()
            .map(|name| AlignmentInput {
                relative_path: PathBuf::from(name),
                expected_bytes: fs::metadata(root.join(name)).unwrap().len(),
            })
            .collect(),
        reference_fasta: Some(root.join("reference.fa")),
        root,
        assay: "WGS".to_owned(),
        project_context: "human_research".to_owned(),
    }
}

#[test]
fn canonical_alignment_exports_reconcile_and_reject_tampering() {
    let result = run(&request(), || false, |_, _| {}).unwrap();
    result.verify().unwrap();
    let mut changed_profile = result.clone();
    changed_profile.report.profiles[0].points[0].value += 1.0;
    assert!(changed_profile.verify().is_err());
    assert_eq!(result.sources.len(), 2);
    assert_eq!(
        result
            .report
            .metrics
            .iter()
            .filter(|m| m.id == "alignment.records.total")
            .count(),
        2
    );
    assert_eq!(
        result
            .report
            .profiles
            .iter()
            .filter(|p| p.id == "coverage.depth.distribution")
            .count(),
        2
    );
    for source in &result.sources {
        let metrics: Vec<_> = result
            .report
            .metrics
            .iter()
            .filter(|m| m.scope.id == source.artifact_id)
            .collect();
        assert_eq!(
            metrics
                .iter()
                .find(|m| m.id == "alignment.records.total")
                .unwrap()
                .value,
            2.0
        );
        assert_eq!(
            metrics
                .iter()
                .find(|m| m.id == "alignment.mapped.fraction")
                .unwrap()
                .value,
            0.5
        );
        assert!(
            metrics
                .iter()
                .all(|m| m.status == EvidenceStatus::NotEvaluated)
        );
        assert!(
            !metrics
                .iter()
                .any(|m| m.id == "alignment.proper_pair.fraction")
        );
    }
    let parent =
        std::env::temp_dir().join(format!("seqqc-alignment-export-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&parent).unwrap();
    let output = export_alignment_run(&result, &parent).unwrap();
    let saved: seqqc_reporting::CanonicalReport =
        serde_json::from_slice(&fs::read(output.join("report.json")).unwrap()).unwrap();
    assert_eq!(saved, result.report);
    for name in [
        "metrics.csv",
        "metrics.tsv",
        "report.html",
        "report.pdf",
        "source-artifacts.json",
    ] {
        assert!(fs::metadata(output.join(name)).unwrap().len() > 0);
    }
    assert!(
        fs::read(output.join("report.pdf"))
            .unwrap()
            .starts_with(b"%PDF-")
    );
    assert!(export_alignment_run_with_cancel(&result, &parent, || true).is_err());
    let mut changed = result;
    changed.report.metrics[0].value += 1.0;
    assert!(export_alignment_run(&changed, &parent).is_err());
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
    fs::remove_dir_all(parent).unwrap();
}

#[test]
fn cancelled_changed_duplicate_and_escaping_requests_fail() {
    let mut request = request();
    assert_eq!(
        run(&request, || true, |_, _| {}).unwrap_err().kind(),
        std::io::ErrorKind::Interrupted
    );
    request.inputs[0].expected_bytes += 1;
    assert!(run(&request, || false, |_, _| {}).is_err());
    request.inputs[0].expected_bytes -= 1;
    request.inputs.push(request.inputs[0].clone());
    assert!(run(&request, || false, |_, _| {}).is_err());
    request.inputs.pop();
    request.inputs[0].relative_path = PathBuf::from("../outside.bam");
    assert!(run(&request, || false, |_, _| {}).is_err());
}
