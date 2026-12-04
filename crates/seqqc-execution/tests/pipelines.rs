use seqqc_execution::pipelines::{
    PipelineManifest, PipelineOptions, PipelineProject, export_pipeline_projects,
};
use std::{fs, path::PathBuf};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("seqqc-pipelines-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn project() -> PipelineProject {
    PipelineProject {
        project_id: "11111111-1111-4111-8111-111111111111".to_owned(),
        display_name: "Quoted \"project\" $value".to_owned(),
        assay: "WES".to_owned(),
        context: "preclinical".to_owned(),
    }
}

#[test]
fn both_engines_preserve_nested_inputs_and_unconfirmed_pairing_without_code_interpolation() {
    let fixture = Fixture::new();
    let root = fixture.0.join("inputs");
    fs::create_dir(&root).unwrap();
    fs::create_dir(root.join("nested")).unwrap();
    for name in [
        "A_R1.fastq",
        "A_R2.fastq",
        "orphan_R1.fastq",
        "=1+1.fastq",
        "λ quotes' $value; [x].bam",
    ] {
        fs::write(root.join("nested").join(name), b"synthetic inventory").unwrap();
    }
    let discovery = seqqc_discovery::discover(&root).unwrap();
    let options = PipelineOptions {
        execution_root: Some("/mnt/data with spaces/$value".to_owned()),
        ..PipelineOptions::default()
    };
    let output =
        export_pipeline_projects(&project(), &discovery, &options, &fixture.0, || false).unwrap();
    assert_eq!(
        fs::read(output.join("nextflow/inputs.json")).unwrap(),
        fs::read(output.join("snakemake/inputs.json")).unwrap()
    );
    let manifest: PipelineManifest =
        serde_json::from_slice(&fs::read(output.join("nextflow/inputs.json")).unwrap()).unwrap();
    assert_eq!(manifest.inputs.len(), 5);
    assert!(
        manifest
            .inputs
            .iter()
            .all(|input| !input.pairing_confirmed && input.relative_path.starts_with("nested/"))
    );
    assert!(
        manifest
            .inputs
            .iter()
            .any(|input| input.pairing_status == "paired_candidate")
    );
    assert!(
        manifest
            .inputs
            .iter()
            .any(|input| input.pairing_status == "missing_mate")
    );
    let config: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("nextflow/config.json")).unwrap()).unwrap();
    assert_eq!(config["input_root"], "/mnt/data with spaces/$value");
    assert!(
        fs::read_to_string(output.join("nextflow/inputs.tsv"))
            .unwrap()
            .contains("'=1+1.fastq")
            || fs::read_to_string(output.join("nextflow/inputs.tsv"))
                .unwrap()
                .contains("nested/=1+1.fastq")
    );
    for name in [
        "nextflow/main.nf",
        "nextflow/nextflow.config",
        "snakemake/Snakefile",
    ] {
        let text = fs::read_to_string(output.join(name)).unwrap();
        assert!(!text.contains("λ quotes"));
        assert!(!text.contains("Quoted"));
    }
    assert!(!output.join("nextflow/results").exists());
}

#[test]
fn cancelled_invalid_and_changed_exports_never_publish_partial_projects() {
    let fixture = Fixture::new();
    let root = fixture.0.join("inputs");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("A.fastq"), b"synthetic").unwrap();
    let mut discovery = seqqc_discovery::discover(&root).unwrap();
    let options = PipelineOptions::default();
    let calls = std::cell::Cell::new(0);
    assert!(
        export_pipeline_projects(&project(), &discovery, &options, &fixture.0, || {
            calls.set(calls.get() + 1);
            calls.get() >= 5
        })
        .is_err()
    );
    assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 1);
    assert!(
        export_pipeline_projects(&project(), &discovery, &options, &fixture.0, || true).is_err()
    );
    let invalid = PipelineOptions {
        nextflow: false,
        snakemake: false,
        ..options.clone()
    };
    assert!(
        export_pipeline_projects(&project(), &discovery, &invalid, &fixture.0, || false).is_err()
    );
    let invalid = PipelineOptions {
        execution_root: Some("D:relative".to_owned()),
        ..options.clone()
    };
    assert!(
        export_pipeline_projects(&project(), &discovery, &invalid, &fixture.0, || false).is_err()
    );
    discovery.files.push(discovery.files[0].clone());
    assert!(
        export_pipeline_projects(&project(), &discovery, &options, &fixture.0, || false).is_err()
    );
    discovery.files.pop();
    let brace_root = fixture.0.join("brace{input}");
    fs::create_dir(&brace_root).unwrap();
    fs::write(brace_root.join("B.fastq"), b"synthetic").unwrap();
    let braces = seqqc_discovery::discover(&brace_root).unwrap();
    assert!(export_pipeline_projects(&project(), &braces, &options, &fixture.0, || false).is_err());
    fs::write(root.join("A.fastq"), b"changed and larger").unwrap();
    assert!(
        export_pipeline_projects(&project(), &discovery, &options, &fixture.0, || false).is_err()
    );
    assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 2);
}
