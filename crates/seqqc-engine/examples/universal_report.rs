//! Run synthetic qualification data prepared by `universal_fixture`.
use seqqc_engine::{alignment, fastq};
use std::{fs, path::PathBuf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Expected fixture directory")?,
    )
    .canonicalize()?;
    let exports = root.join("exports");
    fs::create_dir(&exports)?;
    let result = alignment::run(
        &alignment::AlignmentRunRequest {
            root: root.clone(),
            inputs: ["input.bam", "input.cram"]
                .iter()
                .map(|name| {
                    Ok(alignment::AlignmentInput {
                        relative_path: PathBuf::from(name),
                        expected_bytes: fs::metadata(root.join(name))?.len(),
                    })
                })
                .collect::<std::io::Result<Vec<_>>>()?,
            reference_fasta: Some(root.join("reference.fa")),
            assay: "WGS".to_owned(),
            project_context: "human_research".to_owned(),
        },
        || false,
        |_, _| {},
    )?;
    println!(
        "{}",
        seqqc_reporting::export_alignment_run(&result, &exports)?.display()
    );
    let result = fastq::run(
        &fastq::FastqRunRequest {
            root: root.clone(),
            inputs: vec![fastq::FastqInput {
                relative_path: PathBuf::from("signals.fastq"),
                expected_bytes: fs::metadata(root.join("signals.fastq"))?.len(),
            }],
            assay: "WGS".to_owned(),
            project_context: "human_research".to_owned(),
        },
        || false,
        |_, _| {},
    )?;
    println!(
        "{}",
        seqqc_reporting::export_fastq_run(&result, &exports)?.display()
    );
    Ok(())
}
