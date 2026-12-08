use seqqc_formats::alignment_qc::analyze;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-data/synthetic/tiny-formats")
}

#[test]
fn bam_and_reference_backed_cram_agree_and_hash_original_bytes() {
    let root = fixtures();
    for name in ["tiny.bam", "tiny.cram"] {
        let path = root.join(name);
        let evidence = analyze(&path, Some(&root.join("reference.fa")), || false).unwrap();
        assert_eq!(evidence.records, 2);
        assert_eq!(evidence.primary, 2);
        assert_eq!(evidence.primary_mapped, 1);
        assert_eq!(evidence.primary_unmapped, 1);
        assert_eq!(evidence.primary_paired, 0);
        assert_eq!(evidence.primary_duplicates, 0);
        assert_eq!(evidence.reference_sequences, 1);
        assert_eq!(evidence.source_bytes, fs::metadata(&path).unwrap().len());
        assert_eq!(
            evidence.source_sha256,
            format!("sha256:{:x}", Sha256::digest(fs::read(path).unwrap()))
        );
    }
}

#[test]
fn cancellation_and_bad_inputs_never_produce_evidence() {
    let root = fixtures();
    assert_eq!(
        analyze(root.join("tiny.bam"), None, || true)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::Interrupted
    );
    assert!(analyze(root.join("tiny.fastq"), None, || false).is_err());
    let path = std::env::temp_dir().join(format!("seqqc-bad-alignment-{}.bam", std::process::id()));
    fs::write(&path, b"not BAM").unwrap();
    assert!(analyze(&path, None, || false).is_err());
    fs::remove_file(path).unwrap();
    for name in ["tiny.bam", "tiny.cram"] {
        let bytes = fs::read(root.join(name)).unwrap();
        let truncated =
            std::env::temp_dir().join(format!("seqqc-truncated-{}-{name}", std::process::id()));
        fs::write(&truncated, &bytes[..bytes.len() / 2]).unwrap();
        assert!(analyze(&truncated, Some(&root.join("reference.fa")), || false).is_err());
        fs::remove_file(truncated).unwrap();
    }
    let polls = std::cell::Cell::new(0);
    assert_eq!(
        analyze(root.join("tiny.bam"), None, || {
            polls.set(polls.get() + 1);
            polls.get() > 1
        })
        .unwrap_err()
        .kind(),
        std::io::ErrorKind::Interrupted
    );
}
