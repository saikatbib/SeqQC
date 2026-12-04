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
