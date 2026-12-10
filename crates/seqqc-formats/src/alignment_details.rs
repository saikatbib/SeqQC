//! CIGAR, MAPQ, TLEN and streaming reference-territory depth evidence.
use noodles::sam::{
    self,
    alignment::{Record, record::cigar::op::Kind},
};
use std::{collections::BTreeMap, io};

/// Limits bound native memory without reporting incomplete coverage as complete.
const MAX_PENDING_EVENTS: usize = 1_000_000;
const MAX_INSERT_BINS: usize = 100_000;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AlignmentDetails {
    pub mapq: BTreeMap<u64, u64>,
    pub reference_names: Vec<String>,
    pub unknown_mapq: u64,
    pub mapped_sequence_bases: u64,
    pub cigar_records: u64,
    pub missing_cigar: u64,
    pub cigar_query_bases: u64,
    pub hard_clipped_bases: u64,
    pub aligned_bases: u64,
    pub inserted_bases: u64,
    pub deleted_bases: u64,
    pub soft_clipped_bases: u64,
    pub hard_clipped_reads: u64,
    pub insert_sizes: BTreeMap<u64, u64>,
    pub insert_unavailable: Option<String>,
    pub coverage: Coverage,
}
impl AlignmentDetails {
    pub(crate) fn new(header: &sam::Header) -> io::Result<Self> {
        Ok(Self {
            reference_names: header
                .reference_sequences()
                .keys()
                .map(ToString::to_string)
                .collect(),
            coverage: Coverage::new(header)?,
            ..Self::default()
        })
    }
    /// Primary mapped records define MAPQ and CIGAR summaries. Depth additionally
    /// excludes duplicate/vendor-fail records; both mate overlaps count separately.
    #[allow(clippy::too_many_lines)] // Keep CIGAR and filter definitions together.
    pub(crate) fn observe(
        &mut self,
        record: &dyn Record,
        header: &sam::Header,
        cancelled: &impl Fn() -> bool,
    ) -> io::Result<()> {
        let flags = record.flags()?;
        if flags.is_secondary() || flags.is_supplementary() || flags.is_unmapped() {
            return Ok(());
        }
        if let Some(q) = record.mapping_quality().transpose()? {
            bump(&mut self.mapq, u64::from(u8::from(q)), 1)?;
        } else {
            add(&mut self.unknown_mapq, 1)?;
        }
        add(
            &mut self.mapped_sequence_bases,
            record.sequence().len() as u64,
        )?;
        let reference = record
            .reference_sequence_id(header)
            .transpose()?
            .ok_or_else(|| invalid("Mapped record has no reference ID"))?;
        let start = usize::from(
            record
                .alignment_start()
                .transpose()?
                .ok_or_else(|| invalid("Mapped record has no position"))?,
        ) as u64
            - 1;
        let reference_length = self
            .coverage
            .lengths
            .get(reference)
            .copied()
            .ok_or_else(|| invalid("Reference ID is outside the header dictionary"))?;
        let eligible = !flags.is_duplicate() && !flags.is_qc_fail();
        if eligible {
            self.coverage.begin(reference, start)?;
        }
        let mut position = start;
        let mut consumed = 0_u64;
        let mut hard = false;
        let mut any_operation = false;
        for operation in record.cigar().iter() {
            if cancelled() {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Alignment QC cancelled",
                ));
            }
            let operation = operation?;
            any_operation = true;
            let length = operation.len() as u64;
            if length == 0 {
                return Err(invalid("Zero-length CIGAR operation"));
            }
            let kind = operation.kind();
            if kind.consumes_read() {
                add(&mut consumed, length)?;
            }
            if kind.consumes_reference() {
                let end = position
                    .checked_add(length)
                    .ok_or_else(|| invalid("CIGAR position overflow"))?;
                if end > reference_length {
                    return Err(invalid("CIGAR extends beyond header reference territory"));
                }
                if matches!(
                    kind,
                    Kind::Match | Kind::SequenceMatch | Kind::SequenceMismatch
                ) {
                    add(&mut self.aligned_bases, length)?;
                    if eligible {
                        self.coverage.block(position, end)?;
                    }
                }
                position = end;
            }
            match kind {
                Kind::Insertion => add(&mut self.inserted_bases, length)?,
                Kind::Deletion => add(&mut self.deleted_bases, length)?,
                Kind::SoftClip => add(&mut self.soft_clipped_bases, length)?,
                Kind::HardClip => {
                    hard = true;
                    add(&mut self.hard_clipped_bases, length)?;
                }
                _ => {}
            }
        }
        if any_operation {
            add(&mut self.cigar_records, 1)?;
        } else {
            add(&mut self.missing_cigar, 1)?;
            if eligible {
                self.coverage
                    .disable("Coverage unavailable: an eligible mapped record has no CIGAR");
            }
        }
        // Missing SEQ is legal; nonempty SEQ must reconcile with CIGAR.
        if !record.sequence().is_empty() && consumed != record.sequence().len() as u64 {
            return Err(invalid("CIGAR read span and SEQ length disagree"));
        }
        add(&mut self.cigar_query_bases, consumed)?;
        if hard {
            add(&mut self.hard_clipped_reads, 1)?;
        }
        if eligible
            && flags.is_segmented()
            && flags.is_properly_segmented()
            && flags.is_first_segment()
            && !flags.is_last_segment()
            && !flags.is_mate_unmapped()
            && record.mate_reference_sequence_id(header).transpose()? == Some(reference)
        {
            let length = u64::from(record.template_length()?.unsigned_abs());
            if length > 0 && self.insert_unavailable.is_none() {
                if self.insert_sizes.len() >= MAX_INSERT_BINS
                    && !self.insert_sizes.contains_key(&length)
                {
                    self.insert_sizes.clear();
                    self.insert_unavailable =
                        Some("Insert-size histogram exceeded 100,000 distinct lengths".to_owned());
                } else {
                    bump(&mut self.insert_sizes, length, 1)?;
                }
            }
        }
        Ok(())
    }
    pub(crate) fn finish(&mut self) -> io::Result<()> {
        self.coverage.finish()
    }
}

/// Depth histogram includes every @SQ base, including unused contigs and zeros.
/// Events are swept at successive eligible record starts, not per reference base.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Coverage {
    pub lengths: Vec<u64>,
    pub territory: u64,
    pub histogram: BTreeMap<u64, u64>,
    pub contig_aligned_bases: Vec<u64>,
    pub unavailable: Option<String>,
    events: BTreeMap<u64, i64>,
    current: Option<usize>,
    previous_start: u64,
    cursor: u64,
    depth: i64,
    completed_territory: u64,
}
impl Coverage {
    fn new(header: &sam::Header) -> io::Result<Self> {
        let lengths = header
            .reference_sequences()
            .values()
            .map(|reference| usize::from(reference.length()) as u64)
            .collect::<Vec<_>>();
        let mut territory = 0;
        for length in &lengths {
            add(&mut territory, *length)?;
        }
        Ok(Self {
            contig_aligned_bases: vec![0; lengths.len()],
            lengths,
            territory,
            ..Self::default()
        })
    }
    fn disable(&mut self, reason: &str) {
        self.unavailable = Some(reason.to_owned());
        self.events.clear();
        self.histogram.clear();
        self.contig_aligned_bases.fill(0);
    }
    fn begin(&mut self, reference: usize, start: u64) -> io::Result<()> {
        if self.unavailable.is_some() {
            return Ok(());
        }
        if let Some(current) = self.current {
            if reference < current || (reference == current && start < self.previous_start) {
                self.disable("Coverage requires coordinate order among eligible primary records; observed out-of-order positions");
                return Ok(());
            }
            if reference != current {
                self.finish_contig()?;
                self.cursor = 0;
                self.depth = 0;
            }
        }
        self.current = Some(reference);
        self.previous_start = start;
        self.sweep(start)
    }
    fn block(&mut self, start: u64, end: u64) -> io::Result<()> {
        if self.unavailable.is_some() {
            return Ok(());
        }
        if self.events.len() + 2 > MAX_PENDING_EVENTS {
            self.disable("Coverage exceeded the 1,000,000 pending CIGAR-event memory limit");
            return Ok(());
        }
        for (position, delta) in [(start, 1_i64), (end, -1)] {
            let value = self.events.entry(position).or_default();
            *value = value
                .checked_add(delta)
                .ok_or_else(|| invalid("Coverage event overflow"))?;
            if *value == 0 {
                self.events.remove(&position);
            }
        }
        if let Some(reference) = self.current {
            add(&mut self.contig_aligned_bases[reference], end - start)?;
        }
        Ok(())
    }
    fn sweep(&mut self, until: u64) -> io::Result<()> {
        while let Some((&position, &delta)) = self.events.first_key_value() {
            if position > until {
                break;
            }
            self.span(position)?;
            self.events.remove(&position);
            self.depth = self
                .depth
                .checked_add(delta)
                .ok_or_else(|| invalid("Coverage depth overflow"))?;
            if self.depth < 0 {
                return Err(invalid("Coverage sweep became negative"));
            }
        }
        self.span(until)
    }
    fn span(&mut self, end: u64) -> io::Result<()> {
        let length = end
            .checked_sub(self.cursor)
            .ok_or_else(|| invalid("Coverage event order error"))?;
        if length > 0 {
            bump(
                &mut self.histogram,
                u64::try_from(self.depth).map_err(|_| invalid("Negative coverage"))?,
                length,
            )?;
        }
        self.cursor = end;
        Ok(())
    }
    fn finish_contig(&mut self) -> io::Result<()> {
        if let Some(reference) = self.current {
            let length = self.lengths[reference];
            self.sweep(length)?;
            add(&mut self.completed_territory, length)?;
            if self.depth != 0 {
                return Err(invalid("Unbalanced coverage events"));
            }
        }
        Ok(())
    }
    fn finish(&mut self) -> io::Result<()> {
        if self.unavailable.is_none() {
            self.finish_contig()?;
            let unused = self
                .territory
                .checked_sub(self.completed_territory)
                .ok_or_else(|| invalid("Coverage territory overflow"))?;
            if unused > 0 {
                bump(&mut self.histogram, 0, unused)?;
            }
        }
        Ok(())
    }
}

pub(crate) fn add(value: &mut u64, amount: u64) -> io::Result<()> {
    *value = value
        .checked_add(amount)
        .ok_or_else(|| invalid("QC counter overflow"))?;
    Ok(())
}
pub(crate) fn bump(values: &mut BTreeMap<u64, u64>, key: u64, amount: u64) -> io::Result<()> {
    add(values.entry(key).or_default(), amount)
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
