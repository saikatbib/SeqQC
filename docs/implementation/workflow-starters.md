# Workflow starter projects

Open a project, scan its input folder, then select **Workflow projects** in the
navigation. Select Nextflow, Snakemake, or both. Set CPUs, memory, task time and
parallelism; optionally enable streaming SHA-256 checks. Generate into an
existing output folder. SeqQC creates a unique `SeqQC-workflows-<UUID>` package.

Each engine gets an independent runnable project: workflow definition,
`config.json`, authoritative `inputs.json`, spreadsheet-safe `inputs.tsv`,
project metadata, a Python inspection helper, `run.sh`, and a README.
FASTQ, BAM and CRAM inputs in nested directories retain their relative paths.
Source sequencing files are referenced, never copied into the package.

If execution happens on Linux, WSL or a server, set the execution-host input
root to the path where that machine mounts the scanned folder. Preserve its
relative directory structure. The generated README describes prerequisites,
dry runs, execution, resume, and scientific workflow extension points.

These starters check readable file presence and discovery-time size, with
optional raw-byte SHA-256. They do not calculate sequencing QC, decode alignment
records, align reads, or implement complete WGS/WES/RNA-seq analysis. Sample,
mate and lane assignments remain proposals with `pairing_confirmed: false`.
Review them before adding paired-read scientific rules.

SeqQC does not install or start either engine. Generated launchers use locally
installed engines; Nextflow starts in offline mode. Engine installation and
future scientific modules may have their own network requirements. Exported
metadata and paths are readable; choose an appropriate destination.

Generation rejects changed-size inputs, traversal, duplicate resolved paths,
invalid resource settings and unsupported filenames. Cancellation removes only
the export's private staging folder. Publication happens after both selected
projects have been written successfully.

Qualification uses synthetic files only. `pipeline_fixture` generates nested
inputs, Unicode and shell punctuation, paired/missing/ambiguous proposals and
opaque alignment-file fixtures. `tools/check-pipeline-starters.py` checks the
Python helper and, with `--run-engines`, executes both projects, checks outputs,
resumes/reruns and verifies hash-option cache invalidation. The CI workflow pins
Nextflow 25.10.4, Java 21 and Snakemake 9.27.2 on Ubuntu with Python 3.12.

## Qualification result

Commit `2b90ad5` passed all eight jobs in
[CI run 47286066680](https://github.com/saikatbib/SeqQC/actions/runs/47286066680):
repository policy, native workspace tests on Windows/macOS/Linux, native
framebuffer qualification on all three platforms, and execution of both
generated starters on Linux. Engine checks covered nine synthetic nested inputs,
dry run, resume/rerun, matching inventories, changed checksum settings, rejected
path escapes and changed sizes. Windows visual review covered the new screen in
three themes at 100% and 200% text size.

Snakemake exports reject input roots or relative paths containing braces because
the engine interprets them as wildcard syntax. The error recommends paths
without braces or a Nextflow-only export. Neither export confirms pairing.
These engineering checks do not replace the outstanding human accessibility,
independent scientific-provider, or physical-deployment reviews.
