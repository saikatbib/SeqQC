# Milestone 2: per-file FASTQ metrics

Current method 0.2.1 adds [universal profiles, adapters, complexity and coverage](m2-universal-qc.md). The original implementation evidence below documents method 0.2.0.
In a project, scan the input folder, open **FASTQ QC**, and confirm Phred+33
from the sequencing or conversion documentation. Select **Run per-file FASTQ
metrics**. Each run covers up to 256 discovered FASTQ or FQ files, including
gzip files. Each file is reported separately, regardless of pairing proposals.

Method 0.2.0 reads complete four-line records. It reports read and base counts,
minimum, maximum and mean read length, the fraction of empty reads, Q20 and
Q30 fractions, and base composition. Q20 and Q30 count positions at or above
the respective score and divide by all base positions. N uses the same
denominator. A, C, G, T and GC use only called A/C/G/T positions. Undefined
values are omitted with an explanation. Phred+33 is declared by the operator;
the method does not infer encoding. See the [NCBI FASTQ format guide](https://www.ncbi.nlm.nih.gov/sra/docs/submitformats/)
and [Illumina's Phred encoding guide](https://help.connected.illumina.com/basespace/files-used-by-basespace/quality-scores).

A run publishes a complete result only after all files pass structural parsing.
The encrypted project keeps its latest completed result and records its
completion in the same transaction. A failed, cancelled, or interrupted run
leaves the previous report available. Source SHA-256 digests cover the original
file bytes, including compression where applicable.

Export creates a separate folder with the five report formats and a source
manifest. Those files are readable outside the app and can include local paths
and filenames. Choose an appropriate destination. The PDF represents non-ASCII
characters as escapes; use JSON for the original spelling.

The metrics are investigational and carry no assay-specific interpretation.
This slice does not include per-cycle profiles, adapter analysis, complexity
estimates, alignment analysis, or checkpointed resume. External providers
remain disabled.

## Windows development verification

The synthetic fixture includes a mixed-quality file, an empty file, and an
all-N file with a Unicode filename. An independent calculation matched all
25 emitted metrics, all three raw source hashes, and CSV and TSV values.
The JSON report passed canonical schema validation. Additional regression
tests cover concatenated and corrupt gzip, cancellation, unsafe paths,
report tampering, encrypted reopen, and cancelled export.

The native qualification build captured the FASTQ screen in three themes at
100% and 200% zoom. At 200%, the results table is below the initial viewport.
These captures are visual evidence for Windows; live assistive technology,
macOS/Linux qualification for this feature, and deployment sign-off remain
separate checks.

The first FASTQ implementation passed all seven jobs in the
[cross-platform CI run](https://github.com/saikatbib/SeqQC/actions/runs/44226787109):
native workspace tests and native screen qualification on Windows, macOS and
Linux, plus repository policy. Human reviews and physical deployment checks
remain pending.

## Multi-file review

The FASTQ page now has an all-file overview showing read/base counts, mean
length, Q20, Q30, GC and N. Select a filename to view its full metric details.
The overview uses canonical values, rounds displayed percentages to two decimal
places, and preserves unavailable measurements as n/a. It does not infer sample
identity, combine mates, or apply biological acceptance thresholds.

The native FASTQ PDF exporter uses the approved professional layout: a summary
dashboard, Q30 comparison chart, per-file measurement tables, shared methods and
metric-identifier reference, and a provenance appendix. Two ordinary 14-metric
files fit on each detail page. Oversized tables paginate with repeated headers
and artifact context. Missing values remain n/a. Other report types retain their
existing PDF layout.

The eight-file operator test export was re-rendered locally without changing its
112 measurements or report digest. JSON, CSV, TSV and HTML remained byte-identical.
The chart-enhanced native PDF has nine pages: overview, quality/read-length
comparisons, called-base composition, four detail pages, methods and provenance.
Both report.json and source-artifacts.json are embedded as
attachments and match the companion export files byte for byte. The exporter
uses standard PDF fonts and vector graphics with no Python runtime, remote
assets, or new dependencies. Non-ASCII display text uses disclosed Unicode
escapes, with original text retained in the JSON attachment. Regression tests
cover oversized Unicode names, PDF syntax escaping, pagination bounds, missing
values, attachment content, cancellation and export integrity. This is
presentation validation, not independent scientific approval.

The added charts derive only from saved metrics. Q20 and Q30 use paired bars
on a shared 0-100% axis; they are inclusive fractions and are not stacked.
Read-length plots show minimum/maximum spans with a mean marker on a common
axis, without inferring distributions. Per-file donuts show A/C/G/T among
called bases only. N is separately labeled against all base positions; other
IUPAC ambiguities are excluded from the donuts. Complete fractions must sum
to one within 1e-9 before a donut is drawn. Missing, non-finite, incomplete or
invalid fractions remain n/a. Rounded labels supplement the full-precision
tables and embedded canonical records. No thresholds or pass/fail judgments
are introduced by chart colors.
