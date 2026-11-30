//! Re-render an existing verified canonical report into a new directory.
use std::{env, fs, io};

use seqqc_reporting::{
    CanonicalReport, FastqRunResult, content_digest, export_all, export_fastq_run,
};

fn main() -> io::Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if !(2..=3).contains(&args.len()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Usage: reexport_report <report.json> <new output directory> [source-artifacts.json]",
        ));
    }
    let report: CanonicalReport =
        serde_json::from_slice(&fs::read(&args[0])?).map_err(io::Error::other)?;
    if content_digest(&report).map_err(io::Error::other)? != report.content_digest {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Report content digest does not match.",
        ));
    }
    if let Some(manifest) = args.get(2) {
        let result = FastqRunResult {
            report,
            sources: serde_json::from_slice(&fs::read(manifest)?).map_err(io::Error::other)?,
        };
        result.verify()?;
        fs::create_dir(&args[1])?;
        println!("{}", export_fastq_run(&result, &args[1])?.display());
    } else {
        fs::create_dir(&args[1])?;
        export_all(&report, &args[1])?;
    }
    Ok(())
}
