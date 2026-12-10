//! Full-stream descriptive alignment flag counts; no duplicate detection or alignment.
use noodles::{bam, cram, fasta, sam::alignment::record::Flags};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

/// Exact counting definition version, separate from the pinned parser version.
pub const METHOD_VERSION: &str = "0.2.1";

/// Record counts. A primary record has neither secondary nor supplementary flag.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AlignmentQc {
    pub details: crate::alignment_details::AlignmentDetails,
    pub records: u64,
    pub primary: u64,
    pub secondary: u64,
    pub supplementary: u64,
    pub primary_mapped: u64,
    pub primary_unmapped: u64,
    pub primary_paired: u64,
    pub primary_proper_pair: u64,
    pub primary_singleton: u64,
    pub primary_duplicates: u64,
    pub primary_qc_fail: u64,
    pub reference_sequences: usize,
    pub source_bytes: u64,
    pub source_sha256: String,
}

/// Parses every BAM/CRAM record and hashes original file bytes in the same pass.
/// CRAM uses only the optional indexed local reference; no download is attempted.
///
/// # Errors
/// Rejects unsupported files, links, parser errors, cancellation, changed metadata
/// and count overflow. Successful parsing is not a complete SAM conformance audit.
pub fn analyze<F: Fn() -> bool>(
    path: impl AsRef<Path>,
    reference: Option<&Path>,
    cancelled: F,
) -> io::Result<AlignmentQc> {
    let path = path.as_ref();
    check(&cancelled)?;
    let extension = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    let is_bam = extension.eq_ignore_ascii_case("bam");
    if !(is_bam || extension.eq_ignore_ascii_case("cram")) || !fs::symlink_metadata(path)?.is_file()
    {
        return Err(invalid(
            "Expected a regular BAM or CRAM file; links are not accepted.",
        ));
    }
    let file = File::open(path)?;
    let before = file.metadata()?;
    let mut source = Source {
        file,
        digest: Sha256::new(),
        bytes: 0,
        cancelled: &cancelled,
    };
    let parsed: io::Result<AlignmentQc> = (|| {
        let mut result = AlignmentQc::default();
        if is_bam {
            let mut reader = bam::io::Reader::new(&mut source);
            let header = reader.read_header()?;
            result.reference_sequences = header.reference_sequences().len();
            result.details = crate::alignment_details::AlignmentDetails::new(&header)?;
            for record in reader.records() {
                check(&cancelled)?;
                let record = record?;
                observe(&mut result, record.flags())?;
                result.details.observe(&record, &header, &cancelled)?;
            }
        } else {
            let repository = reference
                .map(|path| {
                    fasta::io::indexed_reader::Builder::default()
                        .build_from_path(path)
                        .map(fasta::repository::adapters::IndexedReader::new)
                        .map(fasta::Repository::new)
                })
                .transpose()?
                .unwrap_or_default();
            let mut reader = cram::io::reader::Builder::default()
                .set_reference_sequence_repository(repository)
                .build_from_reader(&mut source);
            let header = reader.read_header()?;
            result.reference_sequences = header.reference_sequences().len();
            result.details = crate::alignment_details::AlignmentDetails::new(&header)?;
            for record in reader.records(&header) {
                check(&cancelled)?;
                let record = record?;
                observe(&mut result, record.flags())?;
                result.details.observe(&record, &header, &cancelled)?;
            }
        }
        Ok(result)
    })();
    check(&cancelled)?;
    let mut result = parsed?;
    result.details.finish()?;
    let drained = io::copy(&mut source, &mut io::sink());
    check(&cancelled)?;
    drained?;
    let after = source.file.metadata()?;
    let current = fs::metadata(path)?;
    if source.bytes != before.len()
        || after.len() != before.len()
        || current.len() != before.len()
        || after.modified()? != before.modified()?
        || current.modified()? != before.modified()?
    {
        return Err(invalid(
            "Alignment input changed during analysis; rescan and retry.",
        ));
    }
    result.source_bytes = source.bytes;
    result.source_sha256 = format!("sha256:{:x}", source.digest.finalize());
    Ok(result)
}

fn observe(result: &mut AlignmentQc, flags: Flags) -> io::Result<()> {
    increment(&mut result.records)?;
    if flags.is_secondary() {
        increment(&mut result.secondary)?;
    }
    if flags.is_supplementary() {
        increment(&mut result.supplementary)?;
    }
    if flags.is_secondary() || flags.is_supplementary() {
        return Ok(());
    }
    increment(&mut result.primary)?;
    if flags.is_unmapped() {
        increment(&mut result.primary_unmapped)?;
    } else {
        increment(&mut result.primary_mapped)?;
    }
    if flags.is_segmented() {
        increment(&mut result.primary_paired)?;
        if flags.is_properly_segmented() && !flags.is_unmapped() && !flags.is_mate_unmapped() {
            increment(&mut result.primary_proper_pair)?;
        }
        if !flags.is_unmapped() && flags.is_mate_unmapped() {
            increment(&mut result.primary_singleton)?;
        }
    }
    if flags.is_duplicate() {
        increment(&mut result.primary_duplicates)?;
    }
    if flags.is_qc_fail() {
        increment(&mut result.primary_qc_fail)?;
    }
    Ok(())
}
fn increment(value: &mut u64) -> io::Result<()> {
    *value = value
        .checked_add(1)
        .ok_or_else(|| invalid("Alignment count overflow."))?;
    Ok(())
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn check(cancelled: &impl Fn() -> bool) -> io::Result<()> {
    if cancelled() {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Alignment QC cancelled.",
        ))
    } else {
        Ok(())
    }
}
struct Source<'a, F> {
    file: File,
    digest: Sha256,
    bytes: u64,
    cancelled: &'a F,
}
impl<F: Fn() -> bool> Read for Source<'_, F> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if (self.cancelled)() {
            return Err(io::Error::other("Alignment source stopped"));
        }
        let count = self.file.read(buffer)?;
        self.digest.update(&buffer[..count]);
        self.bytes = self
            .bytes
            .checked_add(count as u64)
            .ok_or_else(|| invalid("Source size overflow."))?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flag_denominators_exclude_nonprimary_and_keep_overlaps() {
        let mut evidence = AlignmentQc::default();
        for bits in [
            0x1 | 0x2 | 0x400,
            0x1 | 0x8 | 0x200,
            0x1 | 0x4,
            0x100 | 0x400,
            0x800,
            0x100 | 0x800,
        ] {
            observe(&mut evidence, Flags::from(bits)).unwrap();
        }
        assert_eq!(evidence.records, 6);
        assert_eq!(evidence.primary, 3);
        assert_eq!(evidence.secondary, 2);
        assert_eq!(evidence.supplementary, 2);
        assert_eq!(evidence.primary_paired, 3);
        assert_eq!(evidence.primary_mapped, 2);
        assert_eq!(evidence.primary_unmapped, 1);
        assert_eq!(evidence.primary_proper_pair, 1);
        assert_eq!(evidence.primary_singleton, 1);
        assert_eq!(evidence.primary_duplicates, 1);
        assert_eq!(evidence.primary_qc_fail, 1);
    }
}
