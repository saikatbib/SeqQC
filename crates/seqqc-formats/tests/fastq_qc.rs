#![allow(linker_messages)]

use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use flate2::{Compression, write::GzEncoder};
use seqqc_formats::fastq_qc::analyze_phred33;
use sha2::{Digest, Sha256};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("seqqc-fastq-qc-{}-{stamp}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

#[test]
fn plain_and_concatenated_gzip_agree_and_hash_original_bytes() {
    let fixture = Fixture::new();
    let a = b"@first description\nACGTN\n+first\n!5?I~\n";
    let b = b"@second\r\nNN\r\n+\r\n!!\r\n";
    let plain = [a.as_slice(), b.as_slice()].concat();
    let compressed = [gzip(a), gzip(b)].concat();
    let plain_path = fixture.0.join("fixture.FASTQ");
    let gzip_path = fixture.0.join("fixture.FQ.GZ");
    fs::write(&plain_path, &plain).unwrap();
    fs::write(&gzip_path, &compressed).unwrap();
    let mut x = analyze_phred33(&plain_path, || false).unwrap();
    let mut y = analyze_phred33(&gzip_path, || false).unwrap();
    assert_eq!((x.reads, x.bases, x.q20_bases, x.q30_bases), (2, 7, 4, 3));
    assert_eq!(
        x.source_sha256,
        format!("sha256:{:x}", Sha256::digest(&plain))
    );
    assert_eq!(
        y.source_sha256,
        format!("sha256:{:x}", Sha256::digest(&compressed))
    );
    x.source_sha256.clear();
    y.source_sha256.clear();
    x.source_bytes = 0;
    y.source_bytes = 0;
    assert_eq!(x, y);
}

#[test]
fn gzip_truncation_crc_failure_and_trailing_garbage_never_return_a_result() {
    let fixture = Fixture::new();
    let complete = gzip(b"@a\nACGT\n+\nIIII\n");
    let mut corrupt = complete.clone();
    let index = corrupt.len() - 8;
    corrupt[index] ^= 1;
    let mut junk = complete.clone();
    junk.extend_from_slice(b"junk");
    for (index, bytes) in [complete[..complete.len() - 4].to_vec(), corrupt, junk]
        .iter()
        .enumerate()
    {
        let path = fixture.0.join(format!("bad-{index}.fastq.gz"));
        fs::write(&path, bytes).unwrap();
        assert!(analyze_phred33(path, || false).is_err());
    }
}

#[test]
fn cancellation_is_polled_while_processing_empty_gzip_members() {
    let fixture = Fixture::new();
    let path = fixture.0.join("empty-members.fastq.gz");
    let bytes = gzip(b"").repeat(20_000);
    fs::write(&path, bytes).unwrap();
    let polls = std::cell::Cell::new(0_u32);
    let error = analyze_phred33(path, || {
        polls.set(polls.get() + 1);
        polls.get() >= 8
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
}
