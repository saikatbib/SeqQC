# Milestone 2: BAM/CRAM descriptive flag metrics

Current method 0.2.1 adds [universal profiles, adapters, complexity and coverage](m2-universal-qc.md). The original implementation evidence below documents method 0.2.0.
Open a project, discover its input folder, and select **BAM/CRAM QC**. The run
reads all discovered BAM and CRAM files (up to 256 per run). For CRAM requiring
reference bases, select an existing local indexed FASTA in **System readiness**.
No aligner, external provider, reference download, or network service is started.

## Method 0.2.0

The pinned noodles 0.115.0 facade parses full input streams. SHA-256 covers raw
source bytes, including BAM compression, while the stream is consumed. File size
is checked against discovery; size and modification time are checked after the
run. These are change checks, not a filesystem snapshot. Cancellation and parser
errors return no partial run. Counts use checked integers and canonical numeric
values reject integers beyond the exact IEEE-754 range.

Flag meanings follow the [SAM 1.6 specification](https://samtools.github.io/hts-specs/SAMv1.pdf).
A primary record has neither secondary (0x100) nor supplementary (0x800) flag.
The counters describe records, not distinct read names, templates, or samples.

| Measurement | Denominator or definition |
| --- | --- |
| All / primary / mapped-primary / unmapped-primary / multi-segment-primary records | Exact counts |
| Secondary / supplementary records and fractions | Flagged count / all records; categories can overlap |
| Mapped / unmapped fractions | Corresponding primary count / all primary records |
| Proper-pair flag fraction | Primary multi-segment records with 0x2 and neither segment nor mate unmapped / all primary multi-segment records |
| Singleton flag fraction | Mapped primary multi-segment records with unmapped-mate flag / all primary multi-segment records |
| Duplicate-flag fraction | 0x400 primary records / all primary records |
| Vendor-QC-failure flag fraction | 0x200 primary records / all primary records |

Duplicate and vendor-QC-failure records are retained in denominators. Supplied
flags are counted; no duplicate detection or template reconciliation is performed.
Zero denominators omit the metric and add an explicit limitation. Empty inputs
retain zero record counts with an empty-input limitation. No biological pass/fail
thresholds or clinical acceptance claims are applied.

## Results and exports

Complete reports and audit records commit together in the encrypted project.
An interrupted run retains the last complete report. Export creates a unique
`SeqQC-Alignment-<UUID>` folder atomically, containing JSON, CSV, TSV, HTML, PDF,
and a source manifest. All exports derive from the same verified canonical report.
PDFs use the professional vector layout, metric tables, denominator explanations,
provenance and embedded report/source JSON. Relative input paths remain readable
in exports. Non-ASCII PDF display text uses disclosed Unicode escapes; embedded
JSON preserves original text.

Not yet measured: mapping quality distributions, clipping, insert size, coverage,
target enrichment, mismatch rate, optical duplication, sample identity or assay
interpretation. Parser acceptance is not a complete SAM conformance audit. Local
CRAM reference identity is not independently fingerprinted or approved by this
slice; review it before using results.

## Engineering checks

Synthetic BAM/CRAM parity and raw hashes, hand-derived flag combinations,
overlapping secondary/supplementary flags, missing denominators, malformed input,
cancellation, changed-size/duplicate/traversal requests, export tampering and
encrypted save/reopen have regression coverage. Native framebuffer qualification
includes the alignment screen in three themes at 100% and 200% text size.
Scientific-provider approval and live human accessibility/deployment reviews
remain separate gates.
