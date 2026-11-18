//! Synthetic/engineering CLI for the same pipeline used by the native desktop.
use seqqc_discovery::{InputKind, discover};
use seqqc_engine::fastq::{FastqInput, FastqRunRequest, run};
use seqqc_reporting::export_fastq_run;
use std::{env, io};

fn main() -> io::Result<()> {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    if arguments.len() != 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Usage: fastq_report <input folder> <existing export parent>; declared Phred+33, WGS/human_research.",
        ));
    }
    let discovery = discover(&arguments[0])?;
    let request = FastqRunRequest {
        root: discovery.root,
        inputs: discovery
            .files
            .into_iter()
            .filter(|file| file.kind == InputKind::Fastq)
            .map(|file| FastqInput {
                relative_path: file.relative_path,
                expected_bytes: file.size_bytes,
            })
            .collect(),
        assay: "WGS".to_owned(),
        project_context: "human_research".to_owned(),
    };
    let result = run(&request, || false, |_, _| {})?;
    let output = export_fastq_run(&result, &arguments[1])?;
    println!("{}", output.display());
    Ok(())
}
