//! Re-render an existing verified canonical report into a new directory.
use std::{env, fs, io};

use seqqc_reporting::{CanonicalReport, content_digest, export_all};

fn main() -> io::Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Usage: reexport_report <report.json> <new output directory>",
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
    fs::create_dir(&args[1])?;
    export_all(&report, &args[1])?;
    Ok(())
}
