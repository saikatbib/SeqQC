//! Hand-derived mixed-flag/CIGAR fixture, independent of the normalization code.
#![allow(clippy::float_cmp)] // Exact small sequence cardinality.
use noodles::sam::alignment::io::Write as _;
use noodles::{bam, cram, fasta, sam};
use seqqc_formats::{alignment_qc::analyze, fastq_qc::analyze_phred33};
use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "seqqc-universal-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn cigar_mapq_insert_and_reference_territory_match_hand_calculation() -> io::Result<()> {
    let fixture = Fixture::new();
    let mut reader = sam::io::Reader::new(
        &include_bytes!("../../../test-data/synthetic/universal-qc/inputs.sam")[..],
    );
    let header = reader.read_header()?;
    let records = reader
        .record_bufs(&header)
        .collect::<io::Result<Vec<_>>>()?;
    let reference = fixture.0.join("reference.fa");
    fs::write(
        &reference,
        ">sq0\nAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n>unused\nAAAAA\n",
    )?;
    let index = fasta::fs::index(&reference)?;
    fasta::fai::fs::write(fixture.0.join("reference.fa.fai"), &index)?;
    let repository = || {
        fasta::Repository::new(vec![
            fasta::Record::new(
                fasta::record::Definition::new("sq0", None),
                fasta::record::Sequence::from(vec![b'A'; 30]),
            ),
            fasta::Record::new(
                fasta::record::Definition::new("unused", None),
                fasta::record::Sequence::from(vec![b'A'; 5]),
            ),
        ])
    };
    for extension in ["bam", "cram"] {
        let path = fixture.0.join(format!("complex.{extension}"));
        if extension == "bam" {
            let mut writer = bam::io::Writer::new(fs::File::create(&path)?);
            writer.write_header(&header)?;
            for record in &records {
                writer.write_alignment_record(&header, record)?;
            }
            writer.try_finish()?;
        } else {
            let mut writer = cram::io::writer::Builder::default()
                .set_reference_sequence_repository(repository())
                .build_from_writer(fs::File::create(&path)?);
            writer.write_header(&header)?;
            for record in &records {
                writer.write_alignment_record(&header, record)?;
            }
            writer.try_finish(&header)?;
        }
        let evidence = analyze(&path, Some(&reference), || false)?;
        assert_eq!(evidence.records, 8);
        assert_eq!(evidence.primary, 6);
        let d = &evidence.details;
        assert_eq!(
            d.mapq.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>(),
            vec![(0, 1), (10, 1), (20, 1), (60, 1)]
        );
        assert_eq!(d.unknown_mapq, 1);
        assert_eq!(d.soft_clipped_bases, 3);
        assert_eq!(d.hard_clipped_bases, 1);
        assert_eq!(d.hard_clipped_reads, 1);
        assert_eq!(d.cigar_query_bases, 29);
        assert_eq!(d.aligned_bases, 25);
        assert_eq!(d.inserted_bases, 1);
        assert_eq!(d.deleted_bases, 1);
        assert_eq!(d.insert_sizes.get(&11), Some(&1));
        assert_eq!(d.coverage.territory, 35);
        assert_eq!(
            d.coverage
                .histogram
                .iter()
                .map(|(k, v)| (*k, *v))
                .collect::<Vec<_>>(),
            vec![(0, 20), (1, 12), (2, 3)]
        );
        assert_eq!(d.coverage.contig_aligned_bases, vec![18, 0]);
        assert!(d.coverage.unavailable.is_none());
    }
    // Reversing valid records makes depth unavailable rather than falsely zero.
    let path = fixture.0.join("unsorted.bam");
    let mut writer = bam::io::Writer::new(fs::File::create(&path)?);
    writer.write_header(&header)?;
    for record in records.iter().rev() {
        writer.write_alignment_record(&header, record)?;
    }
    writer.try_finish()?;
    let evidence = analyze(&path, Some(&reference), || false)?;
    assert_eq!(evidence.records, 8);
    assert!(
        evidence
            .details
            .coverage
            .unavailable
            .as_ref()
            .unwrap()
            .contains("out-of-order")
    );
    assert!(evidence.details.coverage.histogram.is_empty());
    Ok(())
}

#[test]
fn fastq_motifs_redundancy_tail_and_profiles_have_exact_denominators() -> io::Result<()> {
    let fixture = Fixture::new();
    let path = fixture.0.join("signals.fastq");
    fs::write(&path,b"@a\nAGATCGGAAGAG\n+\nIIIIIIIIIIII\n@b\nagatcggaagag\n+\n555555555555\n@c\nGGGGGGGGGG\n+\n!!!!!!!!!!\n@n\nNN\n+\n!!\n@e\n\n+\n\n")?;
    let evidence = analyze_phred33(&path, || false)?;
    let d = &evidence.details;
    assert_eq!(evidence.reads, 5);
    assert_eq!(d.nonempty_reads, 4);
    assert_eq!(d.unique_estimate(), 3.0);
    assert_eq!(d.adapter_reads, [2, 0]);
    assert_eq!(d.adapter_any_reads, 2);
    assert_eq!(d.adapter_motif_bases, 24);
    assert_eq!(d.poly_tails, [0, 0, 1, 0]);
    assert_eq!(d.low_quality_tails, 2);
    assert_eq!(d.gc_evaluable_reads, 3);
    assert_eq!(d.lengths.get(&0), Some(&1));
    assert_eq!(d.kmer_windows, 19);
    assert_eq!(d.cycles[0].qualities[40], 1);
    assert_eq!(d.cycles[0].qualities[20], 1);
    assert_eq!(d.cycles[0].qualities[0], 2);
    assert_eq!(d.cycles[0].bases, [2, 0, 1, 0, 1, 0]);
    Ok(())
}
