# Universal QC oracle fixture

`inputs.sam` is a hand-written, deterministic, non-human fixture created for
SeqQC method 0.2.1. No participant, sample, instrument or reference-genome data
was used. Both references contain only A: `sq0` is 30 bases and `unused` is 5.
Read names are synthetic role labels. The eight records exercise paired flags,
secondary/supplementary flags, duplicate/vendor failure, unknown MAPQ, soft/hard
clipping, insertion, deletion and a splice gap. The declared template length
is 11 bases, matching outer CIGAR coordinates 1..11.

The expected eligible coverage histogram is {0:20, 1:12, 2:3}; aligned depth sum
18 over 35 header bases. Duplicate/vendor-fail/secondary/supplementary records
are excluded from coverage. Mate overlaps are counted separately. Soft-clipped
bases are 3 of 29 primary-mapped CIGAR query bases. One of five such records
is hard-clipped. Known primary MAPQs are 0, 10, 20 and 60; MAPQ 255 is unavailable.

The fixture generator creates BAM and CRAM from this text and an indexed A-only
FASTA in a disposable directory. Generated binary inputs and reports are not
source-controlled. CI additionally compares samtools depth and primary counts.
See [full method and denominator definitions](../../../docs/implementation/m2-universal-qc.md).
