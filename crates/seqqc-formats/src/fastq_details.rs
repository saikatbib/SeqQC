//! Bounded, deterministic full-stream FASTQ profiles and sequence redundancy.
// Entropy uses at most 1 MiB/read; HLL casts are explicitly approximate, not exact counts.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use crate::alignment_details::{add, bump};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io};

/// Individual cycles 1..4096; the last bin pools every later position.
pub const CYCLES: usize = 4096;
pub const TRACKED_SEQUENCES: usize = 100_000;
pub const ADAPTERS: [(&str, &[u8]); 2] = [
    ("Illumina universal 12-mer", b"AGATCGGAAGAG"),
    ("Nextera 12-mer", b"CTGTCTCTTATA"),
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cycle {
    pub qualities: [u64; 94],
    pub bases: [u64; 6],
}
impl Default for Cycle {
    fn default() -> Self {
        Self {
            qualities: [0; 94],
            bases: [0; 6],
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FastqDetails {
    pub cycles: Vec<Cycle>,
    pub lengths: BTreeMap<u64, u64>,
    pub mean_quality: [u64; 94],
    pub gc_percent: [u64; 101],
    pub gc_evaluable_reads: u64,
    pub nonempty_reads: u64,
    pub low_quality_tails: u64,
    pub poly_tails: [u64; 4],
    pub entropy_millibits: BTreeMap<u64, u64>,
    pub kmer_counts: Vec<u64>,
    pub kmer_windows: u64,
    pub adapter_reads: [u64; 2],
    pub adapter_any_reads: u64,
    pub adapter_motif_bases: u64,
    pub adapter_first_positions: [BTreeMap<u64, u64>; 2],
    pub tracked: BTreeMap<[u8; 32], u64>,
    pub tracking_saturated: bool,
    pub registers: Vec<u8>,
}
impl Default for FastqDetails {
    fn default() -> Self {
        Self {
            cycles: Vec::new(),
            lengths: BTreeMap::new(),
            mean_quality: [0; 94],
            gc_percent: [0; 101],
            gc_evaluable_reads: 0,
            nonempty_reads: 0,
            low_quality_tails: 0,
            poly_tails: [0; 4],
            entropy_millibits: BTreeMap::new(),
            kmer_counts: vec![0; 4096],
            kmer_windows: 0,
            adapter_reads: [0; 2],
            adapter_any_reads: 0,
            adapter_motif_bases: 0,
            adapter_first_positions: std::array::from_fn(|_| BTreeMap::new()),
            tracked: BTreeMap::new(),
            tracking_saturated: false,
            registers: vec![0; 16384],
        }
    }
}

impl FastqDetails {
    #[allow(clippy::too_many_lines)] // Shared single-pass evidence accumulation.
    pub(crate) fn observe(&mut self, sequence: &[u8], qualities: &[u8]) -> io::Result<()> {
        bump(&mut self.lengths, sequence.len() as u64, 1)?;
        if sequence.is_empty() {
            return Ok(());
        }
        add(&mut self.nonempty_reads, 1)?;
        let upper = sequence
            .iter()
            .map(u8::to_ascii_uppercase)
            .collect::<Vec<_>>();
        let mut counts = [0_u64; 4];
        let mut quality_sum = 0_u64;
        let mut kmer = 0_usize;
        let mut run = 0_usize;
        for (position, (&base, &quality)) in upper.iter().zip(qualities).enumerate() {
            let index = match base {
                b'A' => 0,
                b'C' => 1,
                b'G' => 2,
                b'T' => 3,
                b'N' => 4,
                _ => 5,
            };
            let cycle = position.min(CYCLES);
            if self.cycles.len() <= cycle {
                self.cycles.resize_with(cycle + 1, Cycle::default);
            }
            add(&mut self.cycles[cycle].bases[index], 1)?;
            add(
                &mut self.cycles[cycle].qualities[usize::from(quality - 33)],
                1,
            )?;
            add(&mut quality_sum, u64::from(quality - 33))?;
            if index < 4 {
                counts[index] += 1;
                kmer = ((kmer << 2) | index) & 4095;
                run += 1;
                if run >= 6 {
                    add(&mut self.kmer_counts[kmer], 1)?;
                    add(&mut self.kmer_windows, 1)?;
                }
            } else {
                kmer = 0;
                run = 0;
            }
        }
        add(
            &mut self.mean_quality
                [usize::try_from(quality_sum / sequence.len() as u64).map_err(io::Error::other)?],
            1,
        )?;
        let called = counts.iter().sum::<u64>();
        if let Some(gc_percent) = ((counts[1] + counts[2]) * 100).checked_div(called) {
            let gc = usize::try_from(gc_percent).map_err(io::Error::other)?;
            add(&mut self.gc_percent[gc], 1)?;
            add(&mut self.gc_evaluable_reads, 1)?;
            let entropy = counts
                .iter()
                .filter(|&&count| count > 0)
                .map(|&count| {
                    let p = count as f64 / called as f64;
                    -p * p.log2()
                })
                .sum::<f64>();
            bump(
                &mut self.entropy_millibits,
                (entropy * 1000.0).round() as u64,
                1,
            )?;
        }
        let tail = &qualities[qualities.len().saturating_sub(5)..];
        if tail.iter().map(|q| u64::from(q - 33)).sum::<u64>() < 20 * tail.len() as u64 {
            add(&mut self.low_quality_tails, 1)?;
        }
        if upper.len() >= 10 {
            for (index, base) in b"ACGT".iter().enumerate() {
                if upper[upper.len() - 10..].iter().all(|b| b == base) {
                    add(&mut self.poly_tails[index], 1)?;
                }
            }
        }
        let mut motif_bases: Option<Vec<bool>> = None;
        for (index, (_, motif)) in ADAPTERS.iter().enumerate() {
            let mut first = None;
            for (position, window) in upper.windows(motif.len()).enumerate() {
                if window == *motif {
                    first.get_or_insert(position);
                    let covered = motif_bases.get_or_insert_with(|| vec![false; upper.len()]);
                    covered[position..position + motif.len()].fill(true);
                }
            }
            if let Some(position) = first {
                add(&mut self.adapter_reads[index], 1)?;
                bump(
                    &mut self.adapter_first_positions[index],
                    position.min(CYCLES) as u64 + 1,
                    1,
                )?;
            }
        }
        if let Some(covered) = motif_bases {
            add(&mut self.adapter_any_reads, 1)?;
            add(
                &mut self.adapter_motif_bases,
                covered.iter().filter(|&&hit| hit).count() as u64,
            )?;
        }
        let hash: [u8; 32] = Sha256::digest(&upper).into();
        if let Some(count) = self.tracked.get_mut(&hash) {
            add(count, 1)?;
        } else if self.tracked.len() < TRACKED_SEQUENCES {
            self.tracked.insert(hash, 1);
        } else {
            self.tracking_saturated = true;
        }
        // SHA-256's first 64 bits drive HyperLogLog p=14. No read names or raw
        // full sequences are retained. Registers use the remaining 50 bits.
        let bits = u64::from_be_bytes(hash[..8].try_into().map_err(io::Error::other)?);
        let index = (bits >> 50) as usize;
        let rank = ((bits << 14).leading_zeros() + 1).min(51) as u8;
        self.registers[index] = self.registers[index].max(rank);
        Ok(())
    }
    /// Full-sequence, case-normalized, orientation-sensitive cardinality.
    /// Exact up to the tracking limit; otherwise HLL p=14 with small-range correction.
    #[must_use]
    pub fn unique_estimate(&self) -> f64 {
        if !self.tracking_saturated {
            return self.tracked.len() as f64;
        }
        let m = self.registers.len() as f64;
        let raw = (0.7213 / (1.0 + 1.079 / m)) * m * m
            / self
                .registers
                .iter()
                .map(|&r| 2_f64.powi(-i32::from(r)))
                .sum::<f64>();
        let zero = self
            .registers
            .iter()
            .fold(0_usize, |n, &r| n + usize::from(r == 0));
        let estimate = if raw <= 2.5 * m && zero > 0 {
            m * (m / zero as f64).ln()
        } else {
            raw
        };
        estimate.min(self.nonempty_reads as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_reads_pool_late_cycles_with_observed_denominators() {
        let mut details = FastqDetails::default();
        let sequence = vec![b'A'; CYCLES + 2];
        let mut quality = vec![b'I'; sequence.len()];
        quality[CYCLES + 1] = b'!';
        details.observe(&sequence, &quality).unwrap();
        assert_eq!(details.cycles.len(), CYCLES + 1);
        assert_eq!(details.cycles[CYCLES].bases[0], 2);
        assert_eq!(details.cycles[CYCLES].qualities[40], 1);
        assert_eq!(details.cycles[CYCLES].qualities[0], 1);
    }
    #[test]
    fn hll_is_deterministic_and_tracks_known_distinct_sequences() {
        let mut details = FastqDetails::default();
        for mut number in 0..20_000 {
            let mut sequence = [b'A'; 12];
            for base in &mut sequence {
                *base = b"ACGT"[number & 3];
                number >>= 2;
            }
            details.observe(&sequence, &[b'I'; 12]).unwrap();
        }
        assert!((details.unique_estimate() - 20_000.0).abs() < f64::EPSILON);
        details.tracking_saturated = true;
        let estimate = details.unique_estimate();
        assert!((estimate / 20_000.0 - 1.0).abs() < 0.04, "{estimate}");
        details.tracking_saturated = false;
        for mut number in 20_000..120_000 {
            let mut sequence = [b'A'; 12];
            for base in &mut sequence {
                *base = b"ACGT"[number & 3];
                number >>= 2;
            }
            details.observe(&sequence, &[b'I'; 12]).unwrap();
        }
        assert!(details.tracking_saturated);
        assert_eq!(details.tracked.len(), TRACKED_SEQUENCES);
        let estimate = details.unique_estimate();
        assert!((estimate / 120_000.0 - 1.0).abs() < 0.04, "{estimate}");
        let registers = details.registers.clone();
        details.observe(&[b'A'; 12], &[b'I'; 12]).unwrap();
        assert_eq!(registers, details.registers);
        // Duplicates lift the read-count cap above cardinality, so this also
        // checks raw-estimator error rather than letting a cap hide overestimation.
        for _ in 0..120_000 {
            details.observe(&[b'A'; 12], &[b'I'; 12]).unwrap();
        }
        let estimate = details.unique_estimate();
        assert!((estimate / 120_000.0 - 1.0).abs() < 0.04, "{estimate}");
    }
}
