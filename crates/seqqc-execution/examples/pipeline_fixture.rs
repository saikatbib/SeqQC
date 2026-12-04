//! Disposable synthetic package for engine qualification; never uses a real profile.
use seqqc_execution::pipelines::{PipelineOptions, PipelineProject, export_pipeline_projects};
use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    let root = PathBuf::from(
        env::args_os()
            .nth(1)
            .ok_or_else(|| io::Error::other("Usage: pipeline_fixture <new fixture directory>"))?,
    );
    fs::create_dir(&root)?;
    let input = root.join("synthetic inputs");
    fs::create_dir(&input)?;
    let nested = input.join("nested cohort");
    fs::create_dir(&nested)?;
    for name in [
        "paired_R1.fastq",
        "paired_R2.fastq",
        "orphan_R1.fastq",
        "ambiguous_R1.fastq",
        "ambiguous_R1.fq",
        "ambiguous_R2.fastq",
        "λ quotes' dollars$ [x] {y}; `literal`.fastq",
    ] {
        fs::write(nested.join(name), b"@synthetic\nACGT\n+\nIIII\n")?;
    }
    // Opaque inventory fixtures, not valid alignment records or scientific QC evidence.
    fs::write(input.join("opaque.bam"), b"synthetic BAM inventory fixture")?;
    fs::write(
        input.join("opaque.cram"),
        b"synthetic CRAM inventory fixture",
    )?;
    let discovery = seqqc_discovery::discover(&input)?;
    let project = PipelineProject {
        project_id: "11111111-1111-4111-8111-111111111111".to_owned(),
        display_name: "Synthetic workflow qualification".to_owned(),
        assay: "WGS".to_owned(),
        context: "human_research".to_owned(),
    };
    let options = PipelineOptions {
        compute_sha256: true,
        memory_mib: 128,
        ..PipelineOptions::default()
    };
    let directory = export_pipeline_projects(&project, &discovery, &options, &root, || false)?;
    println!("{}", directory.display());
    Ok(())
}
