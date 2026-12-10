# Milestone 2 universal metric modules (method 0.2.1)

The FASTQ and BAM/CRAM screens now expose distributions and positional profiles
alongside descriptive scalar metrics. Expand **Distributions and positional
profiles**, choose a profile, and inspect its chart or exact values. Saved results
remain encrypted. Full profiles are digest-bound in canonical JSON and embedded
PDF attachments, and export to `profiles.csv` and `profiles.tsv` as well as HTML.
Old reports without profiles retain their original digest and can still reopen.

## Alignment modules

| Module | Definition |
| --- | --- |
| MAPQ | Known MAPQ histogram, nearest-rank median and fraction below 20 among primary mapped records; MAPQ 255 is unavailable and separately counted. Duplicate/vendor-fail records are retained here. |
| Clipping | CIGAR S bases / query-consuming M/I/S/=/X bases; H-flagged records / primary mapped records with supplied CIGAR. Soft/hard clipped bases are also counted. Missing CIGAR is disclosed. |
| Indels | I / (M/=/X + I), and D / (M/=/X + D). N is excluded. Primary mapped records, retaining duplicate/vendor-fail flags. |
| Insert size | Absolute nonzero TLEN from primary proper-pair first segments with both segment/mate mapped to the same contig; 0x40 set and 0x80 clear. Duplicate/vendor-fail excluded. Full histogram, nearest-rank P10/median/P90 and IQR. Counts are eligible first-segment observations, not read-name-confirmed templates. |
| Coverage | Depth histogram over **every @SQ base**, including zero-depth and unused contigs. Primary mapped records, excluding secondary/supplementary, duplicate and vendor-QC-fail. MAPQ cutoff 0, unknown MAPQ included; no base-quality filtering. M/=/X only; D/N/I/S/H excluded. Overlapping mates count separately. |

Coverage reports territory size, mean/minimum/maximum/nearest-rank median, breadth
at 1/10/20/30x, zero fraction, depth coefficient of variation, and per-contig mean
depth indexed by @SQ order. This is common header-territory evidence, not WES
target enrichment, callable territory, GC correction or an independently verified
reference-build assertion. Zero-mean CV is unavailable. No biological thresholds
are applied.

The streaming sweep supports coordinate-ordered eligible records. Observed
out-of-order positions, missing eligible CIGAR or more than 1,000,000 pending
events make coverage explicitly unavailable while other modules remain usable.
Depth is never fabricated as zero after such a failure. More than 100,000 distinct
insert sizes similarly makes that module unavailable. CIGAR spans extending
beyond the declared reference or contradicting nonempty SEQ fail the run.

## FASTQ modules

* Exact length distribution and nearest-rank median, including empty reads.
* Mean base Phred, maximum observed score, per-read floor-mean quality histogram,
  per-cycle mean/median/P10/P90, and positional A/C/G/T/N/other fractions.
* Per-read GC histogram (integer floor percent among A/C/G/T); no-called-base
  reads are excluded rather than assigned zero GC.
* Low-quality tails: last min(5,length) bases with arithmetic mean Phred below
  20, divided by nonempty reads. Poly-A/C/G/T tails require 10 terminal identical
  called bases; denominator is nonempty reads.
* Named adapter panel: exact, case-insensitive `AGATCGGAAGAG` (Illumina universal)
  and `CTGTCTCTTATA` (Nextera) anywhere in sequenced orientation. Per-read and
  cumulative first-position evidence; one hit per motif per read. No mismatch,
  partial-match, reverse-complement search or trimming. A panel hit does not
  establish chemistry or contamination; an absent hit does not exclude other
  technical sequences.
* Mononucleotide Shannon entropy among called bases, rounded to millibits:
  distribution, mean and descriptive fraction below 1 bit. This is composition
  complexity, not a library-size or PCR-duplication estimate.
* Full-stream overlapping A/C/G/T 6-mer counts, resetting across ambiguities.
  Enrichment is observed / IID expected from global mononucleotide frequencies,
  shown for counts at least five. Integer x encodes A=0/C=1/G=2/T=3 in base 4.
* Full-read sequence redundancy is case-normalized and orientation-sensitive.
  SHA-256 keys are exact-counted through 100,000 distinct sequences. After that,
  full-stream HyperLogLog p=14 estimates cardinality (nominal relative standard
  error 0.8125%, not a confidence bound). The first 100,000 keys continue to be
  counted through EOF for tracked multiplicity and abundance profiles. Tracked
  read fraction exposes candidate-set coverage; late sequences may be absent
  from top-tracked and at-least-1%-abundance candidates. No full raw sequences or
  read names are retained. Hash collisions are theoretically possible.

Individual cycles 1–4096 are retained. Bin 4097 pools all later positions, using
observed bases in that bin as denominator. Adapter starts beyond 4096 are pooled
similarly. Charts disclose this limit; pooled-tail quantiles are not individual
late-cycle measurements. Empty denominators omit values and explain missingness.
Existing four-line/Phred+33 declaration and 1 MiB line limits continue to apply.

Sequence redundancy is distinct from alignment/PCR duplication. No library-size
extrapolation, contamination identity, cohort classification or assay acceptance
is inferred. These modules complete the requested descriptive metric additions;
independent scientific acceptance and the milestone's human/release exit gates
remain separate requirements.

## Validation

`test-data/synthetic/universal-qc/inputs.sam` is a hand-derived mixed flag/CIGAR
fixture. Expected header territory is 35 bases; eligible coverage histogram is
{0:20, 1:12, 2:3}, mean 18/35 and breadth >=1 is 15/35. Soft clips are 3/29 query
bases, hard-clipped records 1/5, and one eligible insert observation is 11 bases.
Known MAPQs are 0/10/20/60; one 255 record is unavailable. BAM and CRAM must agree.

The FASTQ signal fixture has five reads (one empty), three unique nonempty
sequences, two exact adapter hits, one poly-G tail, two low-quality tails and 19
called 6-mer windows. Regression checks include pooled cycles, deterministic HLL,
unsorted coverage missingness, canonical reconciliation, tampering and encrypted
reopen. CI's independent oracle additionally compares samtools depth using
`-aa -G 0xF04 -q 0 -Q 0` and primary count using `view -F 0x900`.

References: [SAM 1.6](https://samtools.github.io/hts-specs/SAMv1.pdf),
[samtools depth](https://www.htslib.org/doc/samtools-depth.html),
[Illumina adapter motifs](https://sapac.support.illumina.com/content/dam/illumina-support/help/Illumina_DRAGEN_Bio_IT_Platform_v3_7_1000000141465/Content/SW/Informatics/Dragen/FastQC_Adapter_Kmer_files_fDG.htm),
[HyperLogLog](https://algo.inria.fr/flajolet/Publications/FlFuGaMe07.pdf).
