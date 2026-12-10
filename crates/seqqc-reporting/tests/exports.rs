use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use seqqc_reporting::{CanonicalReport, EvidenceStatus, ReportFinding, ReportMetric, export_all};
use seqqc_reporting::{ReportScope, VersionedId, content_digest};

#[test]
fn every_export_is_derived_from_the_same_metric_values() {
    let output = temporary_directory();
    let report = synthetic_report();
    let paths = export_all(&report, &output).expect("all exports must be written");

    let json: CanonicalReport =
        serde_json::from_slice(&fs::read(paths.json).expect("read JSON")).expect("parse JSON");
    assert_eq!(json, report);
    for path in [&paths.csv, &paths.tsv, &paths.html, &paths.pdf] {
        assert!(path.is_file(), "missing export {}", path.display());
        assert!(fs::metadata(path).expect("read metadata").len() > 50);
    }

    let csv = fs::read_to_string(paths.csv).expect("read CSV");
    let tsv = fs::read_to_string(paths.tsv).expect("read TSV");
    let html = fs::read_to_string(paths.html).expect("read HTML");
    let pdf = fs::read(paths.pdf).expect("read PDF");
    for expected in ["input.files.count", "3", "Needs review"] {
        assert!(csv.contains(expected));
        assert!(tsv.contains(expected));
        assert!(html.contains(expected));
        assert!(String::from_utf8_lossy(&pdf).contains(expected));
    }
    assert!(html.contains("default-src 'none'"));
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(pdf.starts_with(b"%PDF-1.4"));
    assert!(pdf.ends_with(b"%%EOF\n"));

    fs::remove_dir_all(output).expect("remove export directory");
}

#[test]
fn profile_counts_use_compact_axes_without_changing_exported_values() {
    let output = temporary_directory();
    let mut report = synthetic_report();
    report.methods[0].id = "seqqc.alignment-flags".to_owned();
    report.profiles.push(seqqc_reporting::ReportProfile {
        id: "coverage.depth.distribution".to_owned(),
        label: "Synthetic large-count axis".to_owned(),
        scope: report.metrics[0].scope.clone(),
        method: report.methods[0].clone(),
        x_unit: "depth".to_owned(),
        y_unit: "count".to_owned(),
        definition: "Synthetic rendering stress fixture only".to_owned(),
        points: vec![seqqc_reporting::ProfilePoint {
            x: 0,
            value: 1_000_000_000.0,
            observations: 1_000_000_000,
        }],
    });
    report.content_digest = content_digest(&report).unwrap();
    let paths = export_all(&report, &output).unwrap();
    let pdf = fs::read(paths.pdf).unwrap();
    assert!(String::from_utf8_lossy(&pdf).contains("1.0e9"));
    let saved: CanonicalReport = serde_json::from_slice(&fs::read(paths.json).unwrap()).unwrap();
    assert_eq!(saved.profiles, report.profiles);
    assert!(
        fs::read_to_string(output.join("profiles.csv"))
            .unwrap()
            .contains("1000000000")
    );
    fs::remove_dir_all(output).unwrap();
}

#[test]
fn pdf_paginates_every_metric_and_limitation_without_losing_unicode_identity() {
    let output = temporary_directory();
    let mut report = synthetic_report();
    let template = report.metrics[0].clone();
    report.metrics = (0..80)
        .map(|index| {
            let mut metric = template.clone();
            metric.id = format!("test.metric.{index:03}");
            metric.label = format!("Sample-λ-{}-{index}", "long-name-".repeat(12));
            metric
        })
        .collect();
    report.limitations = (0..20)
        .map(|index| format!("limitation-{index:02}"))
        .collect();
    report.content_digest = content_digest(&report).unwrap();
    let paths = export_all(&report, &output).unwrap();
    let pdf = String::from_utf8(fs::read(paths.pdf).unwrap()).unwrap();
    for metric in &report.metrics {
        assert!(pdf.contains(&metric.id));
    }
    for limitation in &report.limitations {
        assert!(pdf.contains(limitation));
    }
    assert!(!pdf.contains("/Count 1 >>"));
    assert!(pdf.contains("Page 2 of"));
    assert!(pdf.contains("\\\\u{3bb}"));
    fs::remove_dir_all(output).unwrap();
}

#[test]
fn professional_fastq_pdf_preserves_missingness_and_embeds_canonical_values() {
    let output = temporary_directory();
    let mut report = synthetic_report();
    report.methods[0].id = "seqqc.fastq-descriptive-phred33".to_owned();
    let mut reads = report.metrics[0].clone();
    reads.id = "fastq.reads.total".to_owned();
    reads.method = report.methods[0].clone();
    reads.label = "sample · λ.fastq · Reads".to_owned();
    reads.scope.kind = "artifact".to_owned();
    reads.value = 800.0;
    let mut q30 = reads.clone();
    q30.id = "fastq.quality.q30_base_fraction".to_owned();
    q30.label = "sample · λ.fastq · Q30 bases".to_owned();
    q30.value = 0.831_157_075_629_747_8;
    let mut empty = reads.clone();
    empty.scope.id = "55555555-5555-4555-8555-555555555555".to_owned();
    empty.label = "empty.fastq · Reads".to_owned();
    empty.value = 0.0;
    report.metrics = vec![reads, q30, empty];
    report.content_digest = content_digest(&report).unwrap();
    let rows = seqqc_reporting::fastq_overview(&report);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].filename, "sample · λ.fastq");
    assert_eq!(rows[0].q30, Some(0.831_157_075_629_747_8));
    assert_eq!(rows[1].reads, Some(0.0));
    assert_eq!(rows[1].q30, None);
    assert_eq!(rows[1].gc, None);
    let paths = export_all(&report, &output).unwrap();
    let pdf = String::from_utf8(fs::read(paths.pdf).unwrap()).unwrap();
    let streams = pdf
        .split("\nstream\n")
        .skip(1)
        .map(|chunk| chunk.split("\nendstream").next().unwrap())
        .filter(|chunk| chunk.starts_with("q\n"))
        .collect::<Vec<_>>();
    assert_eq!(streams.len(), 6);
    assert!(streams[0].contains("83.12%"));
    assert!(streams[0].contains("n/a"));
    assert!(streams[1].contains("Quality & read length"));
    assert!(streams[2].contains("Called-base composition"));
    assert!(streams[3].contains("0.8311570756297478"));
    assert!(streams[3].contains("empty.fastq"));
    assert!(streams[4].contains("fastq.quality.q30_base_fraction"));
    assert!(streams[4].contains("Input mapping needs review"));
    assert!(streams[5].contains("Provenance & audit record"));
    assert!(pdf.contains("/Type /EmbeddedFile"));
    assert!(pdf.contains("/F (report.json)"));
    fs::remove_dir_all(output).unwrap();
}

#[test]
fn professional_pdf_handles_oversized_names_without_off_page_text() {
    let output = temporary_directory();
    let mut report = synthetic_report();
    report.methods[0].id = "seqqc.fastq-descriptive-phred33".to_owned();
    report.metrics[0].method = report.methods[0].clone();
    report.metrics[0].id = "fastq.reads.total".to_owned();
    report.metrics[0].label = format!("λ-{}-) Tj ET.fastq · Reads", "MW".repeat(1_500));
    report.content_digest = content_digest(&report).unwrap();
    let paths = export_all(&report, &output).unwrap();
    let pdf = String::from_utf8(fs::read(paths.pdf).unwrap()).unwrap();
    for stream in pdf
        .split("\nstream\n")
        .skip(1)
        .filter(|stream| stream.starts_with("q\n"))
    {
        for line in stream.split("\nendstream").next().unwrap().lines() {
            let tokens = line.split_whitespace().collect::<Vec<_>>();
            if let Some(index) = tokens.iter().position(|token| *token == "Tf") {
                let y = tokens[index + 2].parse::<f64>().unwrap();
                assert!((20.0..=820.0).contains(&y), "off-page text at {y}");
            }
        }
    }
    assert!(pdf.contains("File 1 \\(see overview\\)"));
    assert!(pdf.contains("/F (report.json)"));
    fs::remove_dir_all(output).unwrap();
}

fn synthetic_report() -> CanonicalReport {
    let timestamp = "2026-08-26T00:00:00Z".to_owned();
    let scope = ReportScope {
        kind: "project".to_owned(),
        id: "11111111-1111-4111-8111-111111111111".to_owned(),
    };
    let method = VersionedId {
        id: "seqqc.input-discovery".to_owned(),
        version: "0.1.0".to_owned(),
    };
    let mut report = CanonicalReport {
        schema_version: "1.0.0".to_owned(),
        report_id: "22222222-2222-4222-8222-222222222222".to_owned(),
        source_run_id: "33333333-3333-4333-8333-333333333333".to_owned(),
        source_manifest_digest: format!("sha256:{}", "a".repeat(64)),
        audience: "guided".to_owned(),
        project_context: "unspecified".to_owned(),
        title: "Synthetic project QC".to_owned(),
        assay: "WGS".to_owned(),
        input_root: "synthetic/local inputs".to_owned(),
        profiles: Vec::new(),
        metrics: vec![ReportMetric {
            schema_version: "1.0.0".to_owned(),
            id: "input.files.count".to_owned(),
            scope: scope.clone(),
            label: "Input files".to_owned(),
            value: 3.0,
            value_type: "integer".to_owned(),
            unit: "files".to_owned(),
            method: method.clone(),
            source_artifact_ids: Vec::new(),
            applicability: "applicable".to_owned(),
            quality: "investigational".to_owned(),
            computed_at: timestamp.clone(),
            status: EvidenceStatus::NeedsReview,
            explanation: "Discovery evidence only; scientific QC has not run.".to_owned(),
        }],
        findings: vec![ReportFinding {
            schema_version: "1.0.0".to_owned(),
            finding_id: "44444444-4444-4444-8444-444444444444".to_owned(),
            rule: VersionedId {
                id: "seqqc.input-readiness".to_owned(),
                version: "0.1.0".to_owned(),
            },
            scope,
            title: "Input mapping needs review".to_owned(),
            status: EvidenceStatus::NeedsReview,
            severity: 1,
            metric_ids: vec!["input.files.count".to_owned()],
            threshold_source: VersionedId {
                id: "seqqc.operational-readiness".to_owned(),
                version: "0.1.0".to_owned(),
            },
            evidence_quality: "investigational".to_owned(),
            content_key: "finding.input_readiness.needs_review".to_owned(),
            content_version: "1.0.0".to_owned(),
            generated_at: timestamp.clone(),
            observation: "One synthetic group is unresolved.".to_owned(),
            next_action: "Confirm sample pairing before analysis.".to_owned(),
        }],
        methods: vec![method],
        limitations: vec!["Milestone 0 synthetic evidence; not for diagnosis.".to_owned()],
        generated_at: timestamp,
        content_digest: format!("sha256:{}", "0".repeat(64)),
    };
    report.content_digest = content_digest(&report).expect("digest report");
    report
}

fn temporary_directory() -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock must be after Unix epoch")
        .as_nanos();
    std::env::temp_dir().join(format!("seqqc-reporting-{}-{nonce}", std::process::id()))
}
