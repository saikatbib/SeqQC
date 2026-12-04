# SeqQC workflow starter

This is a runnable **input-validation starter**, ready to extend with your own
scientific analysis modules. It checks file presence and discovery-time sizes,
and optionally computes raw-byte SHA-256 checksums. It does not perform FASTQ
quality analysis, BAM/CRAM decoding, alignment, or assay-specific analysis.

## Files

- `inputs.json`: authoritative input manifest with portable relative paths,
  sizes, input types, and unconfirmed sample/mate/lane proposals.
- `inputs.tsv`: spreadsheet-safe review copy. Potential formula text is prefixed
  with an apostrophe; use JSON for original names and runtime paths.
- `config.json`: execution input root, CPU/memory/time limits, parallelism,
  output folder, and optional checksumming.
- `project.json`: source project identity, assay/context and template version.
- `scripts/inspect_input.py`: standard-library-only validation task.
- `main.nf` / `nextflow.config`, or `Snakefile`: workflow definition.
- `run.sh`: local launcher; no engine runs during SeqQC export.

## Before running

1. Review `inputs.json`. Pairing is a proposal, including rows labeled
   `paired_candidate`; `pairing_confirmed` is false for every row. Tasks operate
   independently per file and do not merge lanes or silently choose mates.
2. Set `input_root` in `config.json` to the input folder **on the execution host**.
   Relative subdirectory paths are preserved. For WSL, map a Windows input folder
   to its actual mounted path, for example `/mnt/d/data/fastq`. For a server,
   use the server-visible mounted folder. SeqQC does not copy sequencing data.
   Snakemake input paths must not contain `{` or `}` (wildcard syntax).
   Nextflow-only exports support these characters.
3. Install/cache the workflow engine in that environment. The Nextflow starter
   targets Nextflow 25.10.4 with Java 21 and Python 3.10+. The Snakemake starter
   targets Snakemake 9.27.2 and its supported Python environment. Run Nextflow on
   Linux, macOS or WSL; use a supported Linux environment for these starter checks.
4. Review resources and the results folder. Default launchers use local execution;
   no scheduler submission, container pulls or environment downloads are configured.
   Engine installation/caching is separate from this exported project.

## Run

From the generated engine folder:

```sh
# Nextflow: installed engine and runtime must already be cached for offline use.
bash run.sh
bash run.sh -resume

# Snakemake: inspect the DAG, then execute.
bash run.sh --dry-run
bash run.sh
```

Only use the commands for the engine contained in this folder. Runtime outputs
are `results/inventory/input_XXXXXX.json` by default. The launcher forwards quoted
arguments; do not interpolate filenames into shell commands when extending it.
Snakemake's launcher reserves enough local cores for the configured CPUs per task
and maximum parallel tasks. Resource limits remain engine/executor-dependent.

`compute_sha256: false` performs size checks without reading full contents.
Enabling it reads each entire source file, including compressed bytes for gzip
inputs, and can take time for large data. This is a discovery-size snapshot:
same-size changes since export cannot be detected from the manifest alone.
Metadata changes during inspection are rejected. Outputs describe checks only;
`analysis_performed` remains false. No biological acceptance label is assigned.

## Extend

Add Nextflow processes to `main.nf`, or Snakemake rules to `Snakefile`. Confirm
sample identities and pairing before adding paired-read analysis. Configure and
validate your own tools, versions, references and assay parameters. Scientific
providers in SeqQC remain unchanged by this file export.

These project files and runtime logs can contain input locations and sample-name
proposals. Keep them in an appropriate local workspace. No data is uploaded by
the generated inspection helper.

References: [Nextflow processes](https://docs.seqera.io/nextflow/process),
[Nextflow configuration](https://docs.seqera.io/nextflow/config), and
[Snakemake configuration](https://snakemake.readthedocs.io/en/stable/snakefiles/configuration.html).
