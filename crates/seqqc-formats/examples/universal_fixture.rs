//! Synthetic fixtures only: no source data, networks, or third-party executable.
use noodles::sam::alignment::io::Write as _;
use noodles::{bam, cram, fasta, sam};
use std::{fs, io, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Expected new fixture directory")?,
    );
    fs::create_dir(&root)?;
    let sam = include_bytes!("../../../test-data/synthetic/universal-qc/inputs.sam");
    fs::write(root.join("input.sam"), sam)?;
    let mut reader = sam::io::Reader::new(&sam[..]);
    let header = reader.read_header()?;
    let records = reader
        .record_bufs(&header)
        .collect::<io::Result<Vec<_>>>()?;
    let reference = root.join("reference.fa");
    fs::write(
        &reference,
        ">sq0\nAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n>unused\nAAAAA\n",
    )?;
    let index = fasta::fs::index(&reference)?;
    fasta::fai::fs::write(root.join("reference.fa.fai"), &index)?;
    let mut writer = bam::io::Writer::new(fs::File::create(root.join("input.bam"))?);
    writer.write_header(&header)?;
    for record in &records {
        writer.write_alignment_record(&header, record)?;
    }
    writer.try_finish()?;
    let repository = fasta::Repository::new(vec![
        fasta::Record::new(
            fasta::record::Definition::new("sq0", None),
            fasta::record::Sequence::from(vec![b'A'; 30]),
        ),
        fasta::Record::new(
            fasta::record::Definition::new("unused", None),
            fasta::record::Sequence::from(vec![b'A'; 5]),
        ),
    ]);
    let mut writer = cram::io::writer::Builder::default()
        .set_reference_sequence_repository(repository)
        .build_from_writer(fs::File::create(root.join("input.cram"))?);
    writer.write_header(&header)?;
    for record in &records {
        writer.write_alignment_record(&header, record)?;
    }
    writer.try_finish(&header)?;
    fs::write(root.join("signals.fastq"),b"@a\nAGATCGGAAGAG\n+\nIIIIIIIIIIII\n@b\nagatcggaagag\n+\n555555555555\n@c\nGGGGGGGGGG\n+\n!!!!!!!!!!\n@n\nNN\n+\n!!\n@e\n\n+\n\n")?;
    println!("{}", root.display());
    Ok(())
}
