//! Normalize full-stream profiles without inventing zero-denominator values.
#![allow(clippy::cast_precision_loss)] // Integer values pass exact() before normalization; estimates are explicitly labelled.
use seqqc_formats::{
    alignment_qc::AlignmentQc,
    fastq_details::{ADAPTERS, CYCLES},
    fastq_qc::FastqQc,
};
use seqqc_reporting::{
    CanonicalReport, EvidenceStatus, ProfilePoint, ReportMetric, ReportProfile, ReportScope,
    SourceArtifact,
};
use std::{collections::BTreeMap, io};

fn exact(value: u64) -> io::Result<f64> {
    if value > 1 << 53 {
        Err(io::Error::other("QC integer exceeds exact report range"))
    } else {
        Ok(value as f64)
    }
}
fn ratio(n: u64, d: u64) -> io::Result<Option<f64>> {
    if d == 0 {
        Ok(None)
    } else {
        Ok(Some(exact(n)? / exact(d)?))
    }
}
fn count(values: &BTreeMap<u64, u64>) -> io::Result<u64> {
    values.values().try_fold(0_u64, |sum, &v| {
        sum.checked_add(v)
            .ok_or_else(|| io::Error::other("Histogram count overflow"))
    })
}
fn quantile(
    values: &BTreeMap<u64, u64>,
    numerator: u64,
    denominator: u64,
) -> io::Result<Option<f64>> {
    let n = count(values)?;
    if n == 0 {
        return Ok(None);
    }
    // Nearest-rank percentile (1-based ceil(p*N)), with p=0 selecting minimum.
    let rank = (u128::from(n) * u128::from(numerator))
        .div_ceil(u128::from(denominator))
        .max(1);
    let mut cumulative = 0_u128;
    for (&value, &frequency) in values {
        cumulative += u128::from(frequency);
        if cumulative >= rank {
            return Ok(Some(exact(value)?));
        }
    }
    Ok(None)
}
fn metric(
    report: &mut CanonicalReport,
    source: &SourceArtifact,
    id: &str,
    label: &str,
    value: Option<f64>,
    unit: &str,
    definition: &str,
) {
    if let Some(value) = value {
        report.metrics.push(ReportMetric {
            schema_version: "1.0.0".to_owned(),
            id: id.to_owned(),
            scope: ReportScope {
                kind: "artifact".to_owned(),
                id: source.artifact_id.clone(),
            },
            label: format!("{} · {label}", source.relative_path),
            value,
            value_type: "number".to_owned(),
            unit: unit.to_owned(),
            method: report.methods[0].clone(),
            source_artifact_ids: vec![source.artifact_id.clone()],
            applicability: "applicable".to_owned(),
            quality: "investigational".to_owned(),
            computed_at: report.generated_at.clone(),
            status: EvidenceStatus::NotEvaluated,
            explanation: definition.to_owned(),
        });
    } else {
        report.limitations.push(format!(
            "{}: {id} unavailable: zero denominator or no eligible observations. {definition}",
            source.relative_path
        ));
    }
}
#[allow(clippy::too_many_arguments)] // Canonical profile metadata is explicit at the normalization boundary.
fn profile(
    report: &mut CanonicalReport,
    source: &SourceArtifact,
    id: &str,
    label: &str,
    x: &str,
    y: &str,
    definition: &str,
    points: Vec<ProfilePoint>,
) {
    if !points.is_empty() {
        report.profiles.push(ReportProfile {
            id: id.to_owned(),
            label: format!("{} · {label}", source.relative_path),
            scope: ReportScope {
                kind: "artifact".to_owned(),
                id: source.artifact_id.clone(),
            },
            method: report.methods[0].clone(),
            x_unit: x.to_owned(),
            y_unit: y.to_owned(),
            definition: definition.to_owned(),
            points,
        });
    }
}
fn histogram(
    report: &mut CanonicalReport,
    source: &SourceArtifact,
    id: &str,
    label: &str,
    x: &str,
    definition: &str,
    values: &BTreeMap<u64, u64>,
) -> io::Result<()> {
    let points = values
        .iter()
        .map(|(&x, &n)| {
            Ok(ProfilePoint {
                x,
                value: exact(n)?,
                observations: n,
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    profile(report, source, id, label, x, "count", definition, points);
    Ok(())
}
fn array_hist(values: &[u64]) -> BTreeMap<u64, u64> {
    values
        .iter()
        .enumerate()
        .filter(|(_, n)| **n > 0)
        .map(|(i, &n)| (i as u64, n))
        .collect()
}

#[allow(clippy::too_many_lines)] // Definitions stay beside scientific normalization.
pub(crate) fn alignment(
    report: &mut CanonicalReport,
    source: &SourceArtifact,
    evidence: &AlignmentQc,
) -> io::Result<()> {
    let d = &evidence.details;
    metric(
        report,
        source,
        "alignment.cigar.missing_records",
        "Mapped records without CIGAR",
        Some(exact(d.missing_cigar)?),
        "record",
        "Primary mapped records without CIGAR. These contribute no inferred clipping and make eligible coverage unavailable.",
    );
    histogram(
        report,
        source,
        "alignment.mapping_quality.distribution",
        "MAPQ distribution",
        "MAPQ",
        "Primary mapped records, including duplicate/vendor-fail flags; MAPQ 255/unavailable is excluded and counted separately.",
        &d.mapq,
    )?;
    metric(
        report,
        source,
        "alignment.mapping_quality.unavailable",
        "Unavailable MAPQ",
        Some(exact(d.unknown_mapq)?),
        "record",
        "Primary mapped records with MAPQ 255/unavailable; never treated as quality 255.",
    );
    metric(
        report,
        source,
        "alignment.mapping_quality.low_fraction",
        "MAPQ below 20",
        ratio(d.mapq.range(..20).map(|(_, n)| n).sum(), count(&d.mapq)?)?,
        "fraction",
        "Primary mapped records with known MAPQ <20 / primary mapped records with known MAPQ. This is an explicit descriptive cutoff, not an assay acceptance rule.",
    );
    metric(
        report,
        source,
        "alignment.mapping_quality.median",
        "Median known MAPQ",
        quantile(&d.mapq, 1, 2)?,
        "MAPQ",
        "Nearest-rank median of known MAPQ among primary mapped records.",
    );
    for (id, label, n, denom, definition) in [
        (
            "alignment.soft_clipped.base_fraction",
            "Soft-clipped base fraction",
            d.soft_clipped_bases,
            d.cigar_query_bases,
            "CIGAR S bases / CIGAR query-consuming M/I/S/=/X bases, primary mapped records; H excluded from denominator. Missing SEQ does not fabricate zero query span.",
        ),
        (
            "alignment.hard_clipped.read_fraction",
            "Hard-clipped record fraction",
            d.hard_clipped_reads,
            d.cigar_records,
            "Primary mapped records with at least one CIGAR H / primary mapped records with a supplied CIGAR. Missing CIGAR records are counted separately.",
        ),
        (
            "alignment.insertion.base_rate",
            "Insertion base rate",
            d.inserted_bases,
            d.aligned_bases
                .checked_add(d.inserted_bases)
                .ok_or_else(|| io::Error::other("Aligned base overflow"))?,
            "CIGAR I bases / M/=/X plus I bases, primary mapped records.",
        ),
        (
            "alignment.deletion.base_rate",
            "Deletion base rate",
            d.deleted_bases,
            d.aligned_bases
                .checked_add(d.deleted_bases)
                .ok_or_else(|| io::Error::other("Aligned base overflow"))?,
            "CIGAR D bases / M/=/X plus D bases, primary mapped records; N skips excluded.",
        ),
    ] {
        metric(
            report,
            source,
            id,
            label,
            ratio(n, denom)?,
            "fraction",
            &format!("{definition} Numerator {n}; denominator {denom}."),
        );
    }
    for (id, label, value) in [
        (
            "alignment.soft_clipped.bases",
            "Soft-clipped bases",
            d.soft_clipped_bases,
        ),
        (
            "alignment.hard_clipped.bases",
            "Hard-clipped bases",
            d.hard_clipped_bases,
        ),
        (
            "alignment.aligned.bases",
            "Aligned query/reference match positions",
            d.aligned_bases,
        ),
    ] {
        metric(
            report,
            source,
            id,
            label,
            Some(exact(value)?),
            "base",
            "Exact CIGAR operation bases among primary mapped records, retaining duplicate/vendor-fail records.",
        );
    }
    let insert_definition = "Absolute nonzero TLEN from primary proper-pair first segments (0x40 set, 0x80 clear), both mates mapped to the same reference; duplicate/vendor-fail flags excluded. One eligible first-segment observation, not read-name-confirmed templates. Nearest-rank quantiles.";
    if let Some(reason) = &d.insert_unavailable {
        report.limitations.push(format!(
            "{}: insert-size metrics unavailable: {reason}",
            source.relative_path
        ));
    } else {
        histogram(
            report,
            source,
            "alignment.insert_size.distribution",
            "Insert-size distribution",
            "base",
            insert_definition,
            &d.insert_sizes,
        )?;
        for (id, label, n, p) in [
            ("alignment.insert_size.p10", "Insert size P10", 1, 10),
            ("alignment.insert_size.median", "Insert size median", 1, 2),
            ("alignment.insert_size.p90", "Insert size P90", 9, 10),
        ] {
            metric(
                report,
                source,
                id,
                label,
                quantile(&d.insert_sizes, n, p)?,
                "base",
                insert_definition,
            );
        }
        let iqr = quantile(&d.insert_sizes, 3, 4)?
            .zip(quantile(&d.insert_sizes, 1, 4)?)
            .map(|(q3, q1)| q3 - q1);
        metric(
            report,
            source,
            "alignment.insert_size.iqr",
            "Insert size IQR",
            iqr,
            "base",
            insert_definition,
        );
        metric(
            report,
            source,
            "alignment.insert_size.observations",
            "Insert-size observations",
            Some(exact(count(&d.insert_sizes)?)?),
            "record",
            insert_definition,
        );
    }
    let c = &d.coverage;
    let coverage_definition = "Territory: every base in every @SQ length, including unused contigs and zero depth. Primary mapped records only; duplicate/vendor-QC-fail excluded; MAPQ cutoff 0 (unknown included), no base-quality filtering; M/=/X only, D/N/I/S/H excluded; mate overlaps count separately. Coordinate order required among eligible records. Header-defined territory is not an independently verified reference build.";
    if let Some(reason) = &c.unavailable {
        report.limitations.push(format!(
            "{}: coverage not evaluated: {reason}. {coverage_definition}",
            source.relative_path
        ));
    } else if c.territory == 0 {
        report.limitations.push(format!(
            "{}: coverage not evaluated because header territory is empty",
            source.relative_path
        ));
    } else {
        histogram(
            report,
            source,
            "coverage.depth.distribution",
            "Coverage depth distribution",
            "depth",
            coverage_definition,
            &c.histogram,
        )?;
        let mut depth_sum = 0_f64;
        let mut squares = 0_f64;
        for (&depth, &bases) in &c.histogram {
            let depth = exact(depth)?;
            let bases = exact(bases)?;
            depth_sum += depth * bases;
            squares += depth * depth * bases;
        }
        let territory = exact(c.territory)?;
        let mean = depth_sum / territory;
        for (id, label, value, unit) in [
            (
                "coverage.territory.bases",
                "Coverage territory",
                Some(territory),
                "base",
            ),
            (
                "coverage.depth.mean",
                "Mean reference depth",
                Some(mean),
                "depth",
            ),
            (
                "coverage.depth.minimum",
                "Minimum reference depth",
                c.histogram.first_key_value().map(|(k, _)| *k as f64),
                "depth",
            ),
            (
                "coverage.depth.maximum",
                "Maximum reference depth",
                c.histogram.last_key_value().map(|(k, _)| *k as f64),
                "depth",
            ),
            (
                "coverage.depth.median",
                "Median reference depth",
                quantile(&c.histogram, 1, 2)?,
                "depth",
            ),
            (
                "coverage.zero_fraction",
                "Zero-depth territory",
                ratio(*c.histogram.get(&0).unwrap_or(&0), c.territory)?,
                "fraction",
            ),
            (
                "coverage.coefficient_of_variation",
                "Depth coefficient of variation",
                if mean > 0.0 {
                    Some((squares / territory - mean * mean).max(0.0).sqrt() / mean)
                } else {
                    None
                },
                "ratio",
            ),
        ] {
            metric(report, source, id, label, value, unit, coverage_definition);
        }
        for threshold in [1, 10, 20, 30] {
            let bases = c.histogram.range(threshold..).map(|(_, n)| n).sum();
            metric(
                report,
                source,
                &format!("coverage.breadth.ge_{threshold}"),
                &format!("Breadth at least {threshold}x"),
                ratio(bases, c.territory)?,
                "fraction",
                coverage_definition,
            );
        }
        let points = c
            .lengths
            .iter()
            .zip(&c.contig_aligned_bases)
            .enumerate()
            .map(|(index, (&length, &bases))| {
                Ok(ProfilePoint {
                    x: index as u64,
                    value: exact(bases)? / exact(length)?,
                    observations: length,
                })
            })
            .collect::<io::Result<Vec<_>>>()?;
        profile(
            report,
            source,
            "coverage.contig.mean",
            "Per-contig mean depth",
            "header_contig_index",
            "depth",
            &format!(
                "{coverage_definition} Header index dictionary: {}",
                d.reference_names
                    .iter()
                    .enumerate()
                    .map(|(i, name)| format!("{i}={name} ({} bases)", c.lengths[i]))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            points,
        );
    }
    Ok(())
}

#[allow(clippy::too_many_lines)] // Definitions stay beside their counting policies.
pub(crate) fn fastq(
    report: &mut CanonicalReport,
    source: &SourceArtifact,
    evidence: &FastqQc,
) -> io::Result<()> {
    let d = &evidence.details;
    metric(
        report,
        source,
        "fastq.adapter.read_fraction",
        "Reads with a panel adapter motif",
        ratio(d.adapter_any_reads, evidence.reads)?,
        "fraction",
        "Reads with either named exact 12-mer motif / all reads. Matches are case-insensitive in sequenced orientation; no mismatch/partial matching, chemistry inference or contamination classification.",
    );
    metric(
        report,
        source,
        "fastq.adapter.base_fraction",
        "Bases covered by matched panel motifs",
        ratio(d.adapter_motif_bases, evidence.bases)?,
        "fraction",
        "Union of bases covered by all exact named 12-mer occurrences (overlaps counted once) / all sequence positions. Only matched motif bases, not inferred adapter tails or trim lengths.",
    );

    metric(
        report,
        source,
        "fastq.quality.mean",
        "Mean base quality",
        ratio(evidence.quality_sum, evidence.bases)?,
        "Phred",
        "Arithmetic mean Phred+33 over all base positions; not mean error probability.",
    );
    metric(
        report,
        source,
        "fastq.quality.maximum_observed",
        "Maximum observed base quality",
        evidence.maximum_quality_ascii.map(|q| f64::from(q - 33)),
        "Phred",
        "Maximum observed declared Phred+33 score. Encoding was operator-declared.",
    );
    let entropy_n = count(&d.entropy_millibits)?;
    let entropy_sum = d
        .entropy_millibits
        .iter()
        .map(|(&e, &n)| e as f64 * n as f64)
        .sum::<f64>();
    metric(
        report,
        source,
        "fastq.complexity.entropy.mean",
        "Mean read composition entropy",
        if entropy_n > 0 {
            Some(entropy_sum / exact(entropy_n)? / 1000.0)
        } else {
            None
        },
        "bit",
        "Mean mononucleotide Shannon entropy of reads with called A/C/G/T; individual values rounded to millibits. No library-size extrapolation.",
    );
    metric(
        report,
        source,
        "fastq.complexity.low_entropy_fraction",
        "Read entropy below 1 bit",
        ratio(
            d.entropy_millibits.range(..1000).map(|(_, n)| n).sum(),
            entropy_n,
        )?,
        "fraction",
        "Reads with rounded mononucleotide entropy below 1000 millibits / reads with called A/C/G/T. Descriptive composition cutoff, not biological acceptance.",
    );
    let candidates = d
        .tracked
        .values()
        .filter(|&&n| u128::from(n) * 100 >= u128::from(d.nonempty_reads))
        .count();
    metric(
        report,
        source,
        "fastq.sequence.overrepresented_tracked",
        "Tracked sequences at least 1%",
        if d.nonempty_reads > 0 {
            Some(exact(candidates as u64)?)
        } else {
            None
        },
        "sequence",
        "First-100,000 distinct full-sequence hashes whose EOF counts reach at least 1% of nonempty reads. Candidate set can omit late new sequences after saturation; evidence of abundance only, not contamination identity.",
    );

    histogram(
        report,
        source,
        "fastq.read_length.distribution",
        "Read-length distribution",
        "base",
        "Full-stream exact lengths, including zero-length reads.",
        &d.lengths,
    )?;
    metric(
        report,
        source,
        "fastq.read_length.median",
        "Median read length",
        quantile(&d.lengths, 1, 2)?,
        "base",
        "Full-stream nearest-rank median, including zero-length reads.",
    );
    histogram(
        report,
        source,
        "fastq.quality.read_mean.distribution",
        "Per-read mean quality",
        "floor_mean_phred",
        "Floor of arithmetic mean Phred+33 per nonempty read; all quality bytes contribute.",
        &array_hist(&d.mean_quality),
    )?;
    histogram(
        report,
        source,
        "fastq.gc.distribution",
        "Per-read GC distribution",
        "floor_percent_gc",
        "G+C / A+C+G+T per read, floored to integer percent. Reads without called A/C/G/T excluded.",
        &array_hist(&d.gc_percent),
    )?;
    histogram(
        report,
        source,
        "fastq.complexity.entropy.distribution",
        "Read composition entropy",
        "millibits",
        "Shannon mononucleotide entropy over called A/C/G/T, rounded to millibits; range 0..2000. Not a library-complexity estimate.",
        &d.entropy_millibits,
    )?;
    let cycle_definition = format!(
        "Cycles 1..{CYCLES} are individual positions; x={} pools ALL later positions. Counts and fractions use observed bases in that bin, not read count. Quantiles use nearest rank. Phred+33 declared.",
        CYCLES + 1
    );
    let mut means = Vec::new();
    let mut medians = Vec::new();
    let mut p10 = Vec::new();
    let mut p90 = Vec::new();
    let mut compositions: [Vec<ProfilePoint>; 6] = std::array::from_fn(|_| Vec::new());
    for (index, cycle) in d.cycles.iter().enumerate() {
        let histogram = array_hist(&cycle.qualities);
        let n = count(&histogram)?;
        if n == 0 {
            continue;
        }
        let sum = histogram
            .iter()
            .map(|(&q, &n)| q as f64 * n as f64)
            .sum::<f64>();
        let point = |value| ProfilePoint {
            x: index as u64 + 1,
            value,
            observations: n,
        };
        means.push(point(sum / exact(n)?));
        medians.push(point(quantile(&histogram, 1, 2)?.unwrap_or_default()));
        p10.push(point(quantile(&histogram, 1, 10)?.unwrap_or_default()));
        p90.push(point(quantile(&histogram, 9, 10)?.unwrap_or_default()));
        for (base, points) in compositions.iter_mut().enumerate() {
            points.push(point(exact(cycle.bases[base])? / exact(n)?));
        }
    }
    for (id, label, points) in [
        ("fastq.quality.cycle.mean", "Per-cycle mean quality", means),
        (
            "fastq.quality.cycle.median",
            "Per-cycle median quality",
            medians,
        ),
        ("fastq.quality.cycle.p10", "Per-cycle P10 quality", p10),
        ("fastq.quality.cycle.p90", "Per-cycle P90 quality", p90),
    ] {
        profile(
            report,
            source,
            id,
            label,
            "cycle_or_pooled_tail",
            "Phred",
            &cycle_definition,
            points,
        );
    }
    for (base, points) in ["a", "c", "g", "t", "n", "other"]
        .into_iter()
        .zip(compositions)
    {
        profile(
            report,
            source,
            &format!("fastq.base.cycle.{base}_fraction"),
            &format!("Per-cycle {} fraction", base.to_uppercase()),
            "cycle_or_pooled_tail",
            "fraction",
            &cycle_definition,
            points,
        );
    }
    metric(
        report,
        source,
        "fastq.quality.low_tail_fraction",
        "Low-quality tail fraction",
        ratio(d.low_quality_tails, d.nonempty_reads)?,
        "fraction",
        "Nonempty reads whose last min(5,length) bases have mean Phred <20 / all nonempty reads. Descriptive threshold, not biological acceptance.",
    );
    for (base, n) in ["a", "c", "g", "t"].into_iter().zip(d.poly_tails) {
        metric(
            report,
            source,
            &format!("fastq.poly_{base}.tail_fraction"),
            &format!("Poly-{} tail fraction", base.to_uppercase()),
            ratio(n, d.nonempty_reads)?,
            "fraction",
            "Reads ending in at least 10 identical specified called bases / nonempty reads; reads shorter than 10 cannot match.",
        );
    }
    for (index, (name, motif)) in ADAPTERS.iter().enumerate() {
        metric(
            report,
            source,
            &format!("fastq.adapter.panel_{index}.read_fraction"),
            &format!("{name} read fraction"),
            ratio(d.adapter_reads[index], evidence.reads)?,
            "fraction",
            &format!(
                "Case-insensitive exact motif {} anywhere in sequenced orientation. One hit per read / all reads; no mismatches, partial matches, reverse-complement search or trimming. Motif evidence is not proof of contamination. Panel may not cover the library chemistry.",
                String::from_utf8_lossy(motif)
            ),
        );
        let mut cumulative = 0;
        let mut points = d.adapter_first_positions[index]
            .iter()
            .map(|(&position, &n)| {
                cumulative += n;
                Ok(ProfilePoint {
                    x: position,
                    value: exact(cumulative)? / exact(evidence.reads)?,
                    observations: evidence.reads,
                })
            })
            .collect::<io::Result<Vec<_>>>()?;
        if evidence.reads > 0 {
            let end = evidence.maximum_length.unwrap_or(0).min(CYCLES + 1) as u64;
            if end > 0 {
                if points.first().is_none_or(|p| p.x > 1) {
                    points.insert(
                        0,
                        ProfilePoint {
                            x: 1,
                            value: 0.0,
                            observations: evidence.reads,
                        },
                    );
                }
                if points.last().is_none_or(|p| p.x < end) {
                    points.push(ProfilePoint {
                        x: end,
                        value: exact(cumulative)? / exact(evidence.reads)?,
                        observations: evidence.reads,
                    });
                }
            }
        }
        profile(
            report,
            source,
            &format!("fastq.adapter.panel_{index}.cumulative"),
            &format!("{name} cumulative evidence"),
            "first_hit_cycle_or_pooled_tail",
            "fraction",
            "Cumulative reads with first exact motif start at or before x / ALL reads; x=4097 pools later starts. No-hit positions are implicit flat steps.",
            points,
        );
    }
    let unique = d.unique_estimate();
    let n = exact(d.nonempty_reads)?;
    let definition = format!(
        "Full nonempty read sequence, case-normalized and orientation-sensitive; no read names retained. {}. Sequence redundancy cannot distinguish biological/PCR duplicates; not alignment duplicate detection or extrapolated library complexity.",
        if d.tracking_saturated {
            "HyperLogLog p=14 estimate (nominal relative standard error 0.8125%); finite-sample error may exceed this and cardinality is capped at observed read count"
        } else {
            "Exact SHA-256 sequence identity counting (hash collisions remain theoretically possible)"
        }
    );
    metric(
        report,
        source,
        "fastq.sequence.unique_estimate",
        "Unique sequence count",
        if n > 0.0 { Some(unique) } else { None },
        "sequence",
        &definition,
    );
    metric(
        report,
        source,
        "fastq.sequence_redundancy.fraction",
        "Sequence redundancy fraction",
        if n > 0.0 {
            Some(1.0 - unique / n)
        } else {
            None
        },
        "fraction",
        &definition,
    );
    let tracked_reads = d.tracked.values().try_fold(0_u64, |sum, &n| {
        sum.checked_add(n)
            .ok_or_else(|| io::Error::other("Tracked read overflow"))
    })?;
    metric(
        report,
        source,
        "fastq.sequence.tracked_read_fraction",
        "Tracked-sequence read fraction",
        ratio(tracked_reads, d.nonempty_reads)?,
        "fraction",
        "Reads matching the first 100,000 distinct full-sequence SHA-256 keys / all nonempty reads. Keys are followed through EOF; late new sequences may be absent from the tracked multiplicity profile.",
    );
    let mut multiplicities = BTreeMap::new();
    for &n in d.tracked.values() {
        *multiplicities.entry(n).or_insert(0) += 1;
    }
    histogram(
        report,
        source,
        "fastq.sequence.multiplicity.distribution",
        "Tracked sequence multiplicities",
        "copies_per_sequence",
        "Exact counts for the first 100,000 distinct sequence hashes tracked through EOF; not an unbiased whole-library extrapolation after saturation.",
        &multiplicities,
    )?;
    let mut top = d.tracked.iter().collect::<Vec<_>>();
    top.sort_by(|(ha, a), (hb, b)| b.cmp(a).then(ha.cmp(hb)));
    let names = top
        .iter()
        .take(16)
        .enumerate()
        .map(|(i, (hash, _))| format!("{}={}", i + 1, hex(*hash)))
        .collect::<Vec<_>>()
        .join("; ");
    let points = top
        .iter()
        .take(16)
        .enumerate()
        .map(|(i, (_, n))| {
            Ok(ProfilePoint {
                x: i as u64 + 1,
                value: exact(**n)?,
                observations: **n,
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    profile(
        report,
        source,
        "fastq.sequence.frequent_tracked",
        "Most frequent tracked sequences",
        "rank",
        "count",
        &format!(
            "Ranked full-sequence SHA-256 keys followed through EOF. Keys: {names}. The candidate set is first-distinct bounded; no raw full sequence retained."
        ),
        points,
    );
    histogram(
        report,
        source,
        "fastq.kmer.distribution",
        "6-mer counts",
        "base4_encoded_6mer",
        "Overlapping called A/C/G/T 6-mers from all reads, reset across ambiguous bases. x encodes A=0,C=1,G=2,T=3 in base 4, most-significant base first.",
        &array_hist(&d.kmer_counts),
    )?;
    let called = exact(evidence.called_bases())?;
    if called > 0.0 && d.kmer_windows > 0 {
        let points = d
            .kmer_counts
            .iter()
            .enumerate()
            .filter(|(_, n)| **n >= 5)
            .filter_map(|(index, &n)| {
                let mut k = index;
                let mut expected = 1.0;
                for _ in 0..6 {
                    expected *= evidence.base_counts[k & 3] as f64 / called;
                    k >>= 2;
                }
                if expected > 0.0 {
                    Some(ProfilePoint {
                        x: index as u64,
                        value: n as f64 / (d.kmer_windows as f64 * expected),
                        observations: n,
                    })
                } else {
                    None
                }
            })
            .collect();
        profile(
            report,
            source,
            "fastq.kmer.enrichment",
            "6-mer observed / IID expected",
            "base4_encoded_6mer",
            "ratio",
            "Observed count / (all called 6-mer windows * product of global mononucleotide frequencies). Only counts >=5. IID composition is a descriptive baseline, not a contamination or acceptance test.",
            points,
        );
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}
