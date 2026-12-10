//! Descriptive, full-stream QC for four-line FASTQ with declared Phred+33.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

use flate2::read::MultiGzDecoder;
use sha2::{Digest, Sha256};

/// Explicit engineering limit per header, sequence, separator, or quality line.
pub const MAX_LINE_BYTES: usize = 1_048_576;
/// Version of the exact counting and denominator definitions.
pub const METHOD_VERSION: &str = "0.2.1";

/// Integer evidence retained without precision loss or sample-name inference.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FastqQc {
    pub details: crate::fastq_details::FastqDetails,
    pub reads: u64,
    pub bases: u64,
    pub empty_reads: u64,
    pub minimum_length: Option<usize>,
    pub maximum_length: Option<usize>,
    /// A, C, G, T, N, other accepted IUPAC ambiguity codes.
    pub base_counts: [u64; 6],
    pub q20_bases: u64,
    pub q30_bases: u64,
    pub quality_sum: u64,
    pub minimum_quality_ascii: Option<u8>,
    pub maximum_quality_ascii: Option<u8>,
    /// Digest of the original file bytes (compressed bytes for gzip inputs).
    pub source_sha256: String,
    pub source_bytes: u64,
}

impl FastqQc {
    #[must_use]
    pub fn called_bases(&self) -> u64 {
        self.base_counts[..4].iter().sum()
    }
}

/// Reads the complete file, checking structure, IUPAC DNA bases and Phred+33.
///
/// The caller must declare this encoding; compatible ASCII ranges alone cannot
/// distinguish legacy Phred+64 input. Multiline FASTQ is explicitly unsupported.
/// No sequence/read identifier is retained in the returned evidence or errors.
///
/// # Errors
/// Returns an error on cancellation, unsupported paths, malformed/truncated
/// input, gzip integrity failures, changed input metadata, or count overflow.
pub fn analyze_phred33<F>(path: impl AsRef<Path>, cancelled: F) -> io::Result<FastqQc>
where
    F: Fn() -> bool,
{
    let mut poll_cancel = &cancelled;
    let path = path.as_ref();
    check_cancelled(&mut poll_cancel)?;
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let gzip = name.ends_with(".fastq.gz") || name.ends_with(".fq.gz");
    let plain = path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("fastq") || extension.eq_ignore_ascii_case("fq")
        });
    if !(gzip || plain) {
        return Err(invalid(
            "[SEQ-FASTQ-001] Expected FASTQ/FQ, optionally gzip compressed.",
        ));
    }
    if fs::symlink_metadata(path)?.file_type().is_symlink() {
        return Err(invalid(
            "[SEQ-FASTQ-002] Symbolic-link input must be reviewed before analysis.",
        ));
    }
    let file = File::open(path)?;
    let before = file.metadata()?;
    if !before.is_file() {
        return Err(invalid("[SEQ-FASTQ-003] Input is not a regular file."));
    }
    let modified = before.modified()?;
    let mut source = DigestReader {
        file,
        digest: Sha256::new(),
        bytes: 0,
        cancelled: &cancelled,
        stopped: false,
    };
    let parsed = if gzip {
        accumulate(
            BufReader::new(MultiGzDecoder::new(&mut source)),
            &mut poll_cancel,
        )
    } else {
        accumulate(BufReader::new(&mut source), &mut poll_cancel)
    };
    if source.stopped {
        return Err(cancellation_error());
    }
    let mut result = parsed?;
    check_cancelled(&mut poll_cancel)?;
    let after = source.file.metadata()?;
    let current = fs::metadata(path)?;
    if before.len() != after.len()
        || source.bytes != before.len()
        || after.modified()? != modified
        || current.len() != before.len()
        || current.modified()? != modified
    {
        return Err(invalid(
            "[SEQ-FASTQ-004] Input changed during analysis; rescan and retry.",
        ));
    }
    result.source_sha256 = format!("sha256:{:x}", source.digest.finalize());
    result.source_bytes = source.bytes;
    Ok(result)
}

struct DigestReader<'a, F> {
    file: File,
    digest: Sha256,
    bytes: u64,
    cancelled: &'a F,
    stopped: bool,
}

impl<F: Fn() -> bool> Read for DigestReader<'_, F> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if (self.cancelled)() {
            self.stopped = true;
            // Buffered readers may automatically retry Interrupted.
            return Err(io::Error::other("FASTQ source stopped"));
        }
        let count = self.file.read(buffer)?;
        self.digest.update(&buffer[..count]);
        add(
            &mut self.bytes,
            u64::try_from(count).map_err(io::Error::other)?,
        )?;
        Ok(count)
    }
}

fn accumulate<R: BufRead, F: FnMut() -> bool>(
    mut reader: R,
    cancelled: &mut F,
) -> io::Result<FastqQc> {
    let mut result = FastqQc::default();
    let mut header = Vec::new();
    let mut sequence = Vec::new();
    let mut separator = Vec::new();
    let mut qualities = Vec::new();
    loop {
        check_cancelled(cancelled)?;
        if !line(&mut reader, &mut header, cancelled)? {
            break;
        }
        let record = result
            .reads
            .checked_add(1)
            .ok_or_else(|| invalid("[SEQ-FASTQ-007] Metric count overflow."))?;
        if header.first() != Some(&b'@') || header.get(1).is_none_or(u8::is_ascii_whitespace) {
            return Err(record_error(record, "missing nonempty @ header"));
        }
        for buffer in [&mut sequence, &mut separator, &mut qualities] {
            if !line(&mut reader, buffer, cancelled)? {
                return Err(record_error(record, "truncated four-line record"));
            }
        }
        if separator.first() != Some(&b'+') {
            return Err(record_error(
                record,
                "missing + separator; multiline FASTQ is unsupported",
            ));
        }
        if separator.len() > 1 && identifier(&separator) != identifier(&header) {
            return Err(record_error(
                record,
                "repeated separator identifier differs from header",
            ));
        }
        if sequence.len() != qualities.len() {
            return Err(record_error(record, "sequence and quality lengths differ"));
        }
        observe(&mut result, &sequence, &qualities, record)?;
        result.details.observe(&sequence, &qualities)?;
    }
    Ok(result)
}

fn observe(result: &mut FastqQc, sequence: &[u8], qualities: &[u8], record: u64) -> io::Result<()> {
    add(&mut result.reads, 1)?;
    add(
        &mut result.bases,
        u64::try_from(sequence.len()).map_err(io::Error::other)?,
    )?;
    if sequence.is_empty() {
        add(&mut result.empty_reads, 1)?;
    }
    result.minimum_length = Some(
        result
            .minimum_length
            .map_or(sequence.len(), |length| length.min(sequence.len())),
    );
    result.maximum_length = Some(
        result
            .maximum_length
            .map_or(sequence.len(), |length| length.max(sequence.len())),
    );
    for (&base, &ascii) in sequence.iter().zip(qualities) {
        let index = match base.to_ascii_uppercase() {
            b'A' => 0,
            b'C' => 1,
            b'G' => 2,
            b'T' => 3,
            b'N' => 4,
            b'R' | b'Y' | b'S' | b'W' | b'K' | b'M' | b'B' | b'D' | b'H' | b'V' => 5,
            _ => {
                return Err(record_error(
                    record,
                    "unsupported DNA base; expected IUPAC DNA symbols",
                ));
            }
        };
        if !(33..=126).contains(&ascii) {
            return Err(record_error(
                record,
                "quality byte outside declared Phred+33 range",
            ));
        }
        add(&mut result.base_counts[index], 1)?;
        let quality = ascii - 33;
        if quality >= 20 {
            add(&mut result.q20_bases, 1)?;
        }
        if quality >= 30 {
            add(&mut result.q30_bases, 1)?;
        }
        add(&mut result.quality_sum, u64::from(quality))?;
        result.minimum_quality_ascii = Some(
            result
                .minimum_quality_ascii
                .map_or(ascii, |value| value.min(ascii)),
        );
        result.maximum_quality_ascii = Some(
            result
                .maximum_quality_ascii
                .map_or(ascii, |value| value.max(ascii)),
        );
    }
    Ok(())
}

fn line<R: BufRead, F: FnMut() -> bool>(
    reader: &mut R,
    buffer: &mut Vec<u8>,
    cancelled: &mut F,
) -> io::Result<bool> {
    buffer.clear();
    loop {
        check_cancelled(cancelled)?;
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buffer.len() > MAX_LINE_BYTES {
                return Err(invalid(
                    "[SEQ-FASTQ-005] FASTQ line exceeds the 1 MiB engineering limit.",
                ));
            }
            return Ok(!buffer.is_empty());
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let take = newline.map_or(available.len(), |position| position + 1);
        if buffer.len() + take > MAX_LINE_BYTES + 2 {
            return Err(invalid(
                "[SEQ-FASTQ-005] FASTQ line exceeds the 1 MiB engineering limit.",
            ));
        }
        buffer.extend_from_slice(&available[..take]);
        reader.consume(take);
        if newline.is_some() {
            buffer.pop();
            if buffer.last() == Some(&b'\r') {
                buffer.pop();
            }
            if buffer.len() > MAX_LINE_BYTES {
                return Err(invalid(
                    "[SEQ-FASTQ-005] FASTQ line exceeds the 1 MiB engineering limit.",
                ));
            }
            return Ok(true);
        }
    }
}

fn check_cancelled<F: FnMut() -> bool>(cancelled: &mut F) -> io::Result<()> {
    if cancelled() {
        Err(cancellation_error())
    } else {
        Ok(())
    }
}

fn cancellation_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::Interrupted,
        "[SEQ-FASTQ-006] FASTQ analysis cancelled.",
    )
}

fn add(value: &mut u64, increment: u64) -> io::Result<()> {
    *value = value
        .checked_add(increment)
        .ok_or_else(|| invalid("[SEQ-FASTQ-007] Metric count overflow."))?;
    Ok(())
}

fn record_error(record: u64, message: &str) -> io::Error {
    invalid(&format!("[SEQ-FASTQ-008] Record {record}: {message}."))
}

fn identifier(line: &[u8]) -> &[u8] {
    let text = &line[1..];
    &text[..text
        .iter()
        .position(u8::is_ascii_whitespace)
        .unwrap_or(text.len())]
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn hand_derived_counts_and_quality_boundaries() {
        let result = accumulate(
            Cursor::new(b"@a\nACGTN\n+\n!5?I~\n@b\nacry\n+b\n5555\n@empty\n\n+\n\n"),
            &mut || false,
        )
        .unwrap();
        assert_eq!((result.reads, result.bases, result.empty_reads), (3, 9, 1));
        assert_eq!(result.base_counts, [2, 2, 1, 1, 1, 2]);
        assert_eq!(
            (result.q20_bases, result.q30_bases, result.quality_sum),
            (8, 3, 263)
        );
        assert_eq!(
            (result.minimum_length, result.maximum_length),
            (Some(0), Some(5))
        );
        assert_eq!(result.called_bases(), 6);
    }

    #[test]
    fn rejects_malformed_records_without_echoing_sequences_or_identifiers() {
        for input in [
            b"@secret\nAC\n+\n!\n".as_slice(),
            b"@secret\nAZ\n+\n!!\n",
            b"@secret\nAC\n+other\n!!\n",
            b"@secret\nAC\n+\n \n",
            b"@secret\nAC\n+\n",
        ] {
            let error = accumulate(Cursor::new(input), &mut || false).unwrap_err();
            assert!(!error.to_string().contains("secret"));
        }
    }

    #[test]
    fn handles_crlf_missing_final_newline_empty_stream_and_cancellation() {
        let result = accumulate(Cursor::new(b"@a\r\nAC\r\n+\r\n!!"), &mut || false).unwrap();
        assert_eq!((result.reads, result.bases), (1, 2));
        assert_eq!(
            accumulate(Cursor::new(b""), &mut || false).unwrap().reads,
            0
        );
        assert_eq!(
            accumulate(Cursor::new(b"@a\nA\n+\n!\n"), &mut || true)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
        let oversized = vec![b'A'; MAX_LINE_BYTES + 3];
        assert!(line(&mut Cursor::new(oversized), &mut Vec::new(), &mut || false).is_err());
    }
}
