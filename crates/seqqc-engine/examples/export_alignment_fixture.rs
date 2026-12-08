//! Export only the repository's small synthetic alignment fixtures for review.
use seqqc_engine::alignment::{AlignmentInput, AlignmentRunRequest, run};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let parent = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Expected existing output parent")?,
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/synthetic/tiny-formats")
        .canonicalize()?;
    let inputs = ["tiny.bam", "tiny.cram"]
        .iter()
        .map(|name| {
            Ok(AlignmentInput {
                relative_path: PathBuf::from(name),
                expected_bytes: fs::metadata(root.join(name))?.len(),
            })
        })
        .collect::<std::io::Result<Vec<_>>>()?;
    let result = run(
        &AlignmentRunRequest {
            reference_fasta: Some(root.join("reference.fa")),
            root,
            inputs,
            assay: "WGS".to_owned(),
            project_context: "human_research".to_owned(),
        },
        || false,
        |_, _| {},
    )?;
    println!(
        "{}",
        seqqc_reporting::export_alignment_run(&result, parent)?.display()
    );
    Ok(())
}
