//! Offline starter project generation; no workflow engine is launched here.
use seqqc_discovery::{DiscoveryResult, GroupStatus, InputKind};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Component, Path, PathBuf},
};

/// Project settings captured when an export starts.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PipelineProject {
    pub project_id: String,
    pub display_name: String,
    pub assay: String,
    pub context: String,
}

/// Both project types are independently runnable and contain their own manifest.
#[derive(Clone, Debug)]
pub struct PipelineOptions {
    pub nextflow: bool,
    pub snakemake: bool,
    pub cpus: u16,
    pub memory_mib: u64,
    pub wall_minutes: u32,
    pub max_parallel_tasks: u16,
    pub compute_sha256: bool,
    pub execution_root: Option<String>,
}
impl Default for PipelineOptions {
    fn default() -> Self {
        Self {
            nextflow: true,
            snakemake: true,
            cpus: 1,
            memory_mib: 1024,
            wall_minutes: 60,
            max_parallel_tasks: 2,
            compute_sha256: false,
            execution_root: None,
        }
    }
}

/// Discovery metadata, not confirmation of sample identity or paired-end layout.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PipelineInput {
    pub input_id: String,
    pub relative_path: String,
    pub kind: String,
    pub expected_bytes: u64,
    pub proposed_sample: String,
    pub mate: Option<u8>,
    pub lane: Option<String>,
    pub chunk: Option<String>,
    pub pair_key: Option<String>,
    pub pairing_status: String,
    pub pairing_confirmed: bool,
}

/// Authoritative, portable relative input list used by both generated engines.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PipelineManifest {
    pub schema_version: String,
    pub snapshot_kind: String,
    pub inputs: Vec<PipelineInput>,
}

/// Writes a unique project package, publishing only after all files are complete.
///
/// # Errors
/// Fails for empty/changed/unsafe input snapshots, invalid resources, cancellation,
/// or I/O errors. Existing output folders and sequencing inputs are not modified.
pub fn export_pipeline_projects<F: Fn() -> bool>(
    project: &PipelineProject,
    discovery: &DiscoveryResult,
    options: &PipelineOptions,
    parent: impl AsRef<Path>,
    cancelled: F,
) -> io::Result<PathBuf> {
    validate(project, options)?;
    let manifest = manifest(discovery, &cancelled)?;
    if options.snakemake
        && (discovery.root.to_string_lossy().contains(['{', '}'])
            || manifest
                .inputs
                .iter()
                .any(|input| input.relative_path.contains(['{', '}']))
            || options
                .execution_root
                .as_ref()
                .is_some_and(|root| root.contains(['{', '}'])))
    {
        return Err(invalid(
            "Snakemake treats braces in input paths as wildcards. Use paths without { or }, or export Nextflow only.",
        ));
    }
    let execution_root = options
        .execution_root
        .clone()
        .unwrap_or_else(|| portable_root(&discovery.root));
    if execution_root.is_empty()
        || execution_root.chars().any(char::is_control)
        || !(execution_root.starts_with('/')
            || execution_root.starts_with("\\\\")
            || (execution_root
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
                && execution_root.as_bytes().get(1) == Some(&b':')
                && matches!(execution_root.as_bytes().get(2), Some(b'/' | b'\\'))))
    {
        return Err(invalid(
            "Execution input root must be an absolute local or mounted path.",
        ));
    }
    let parent = parent.as_ref();
    if !parent.is_dir() {
        return Err(invalid("Choose an existing export parent folder."));
    }
    let id = uuid::Uuid::new_v4();
    let staging = parent.join(format!(".SeqQC-workflows-{id}.tmp"));
    let destination = parent.join(format!("SeqQC-workflows-{id}"));
    check_cancel(&cancelled)?;
    fs::create_dir(&staging)?;
    let result = (|| {
        fs::write(
            staging.join("README.md"),
            "# SeqQC workflow starter projects\n\nOpen the README inside each generated engine folder. These are runnable input-validation starters with extension points for scientific analysis. They do not perform sequencing QC or confirm pairing. No engine is launched by SeqQC.\n",
        )?;
        for (enabled, name) in [
            (options.nextflow, "nextflow"),
            (options.snakemake, "snakemake"),
        ] {
            if enabled {
                check_cancel(&cancelled)?;
                write_project(
                    &staging.join(name),
                    name,
                    project,
                    &manifest,
                    options,
                    &execution_root,
                )?;
            }
        }
        check_cancel(&cancelled)?;
        fs::rename(&staging, &destination)?;
        Ok(destination)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

fn validate(project: &PipelineProject, options: &PipelineOptions) -> io::Result<()> {
    if uuid::Uuid::parse_str(&project.project_id).is_err()
        || project.display_name.trim().is_empty()
        || project.display_name.len() > 1024
    {
        return Err(invalid("Invalid project identity."));
    }
    if !(options.nextflow || options.snakemake)
        || !(1..=256).contains(&options.cpus)
        || !(128..=1_048_576).contains(&options.memory_mib)
        || !(1..=10_080).contains(&options.wall_minutes)
        || !(1..=128).contains(&options.max_parallel_tasks)
    {
        return Err(invalid(
            "Select an engine and bounded, positive task resources.",
        ));
    }
    Ok(())
}

fn manifest(
    discovery: &DiscoveryResult,
    cancelled: &impl Fn() -> bool,
) -> io::Result<PipelineManifest> {
    if discovery.files.is_empty() || discovery.files.len() > 100_000 {
        return Err(invalid("Export requires 1 to 100,000 discovered files."));
    }
    let root = fs::canonicalize(&discovery.root)?;
    if root.to_str().is_none() {
        return Err(invalid("Input root must be representable as Unicode."));
    }
    let statuses = discovery
        .groups
        .iter()
        .flat_map(|group| {
            group
                .r1
                .iter()
                .chain(group.r2.iter())
                .chain(group.files.iter())
                .map(move |path| (path, group.status))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut seen = BTreeSet::new();
    let mut inputs = Vec::new();
    for (index, file) in discovery.files.iter().enumerate() {
        check_cancel(cancelled)?;
        let mut parts = Vec::new();
        for component in file.relative_path.components() {
            let Component::Normal(component) = component else {
                return Err(invalid(
                    "Input paths must be relative descendants of the discovery root.",
                ));
            };
            let part = component
                .to_str()
                .ok_or_else(|| invalid("Input names must be representable as Unicode."))?;
            if part.contains('\\') || part.chars().any(char::is_control) {
                return Err(invalid(
                    "Input paths cannot contain control characters or literal backslashes.",
                ));
            }
            parts.push(part);
        }
        if parts.is_empty() {
            return Err(invalid("Empty input path."));
        }
        let path = root.join(&file.relative_path);
        let real = fs::canonicalize(&path)?;
        let metadata = fs::symlink_metadata(&path)?;
        if !real.starts_with(&root)
            || !seen.insert(real)
            || !metadata.is_file()
            || metadata.len() != file.size_bytes
        {
            return Err(invalid(
                "An input changed, is duplicated, is a link, or escapes the input folder. Rescan before export.",
            ));
        }
        let status = statuses
            .get(&file.relative_path)
            .map_or("unresolved_layout", |status| match status {
                GroupStatus::PairedCandidate => "paired_candidate",
                GroupStatus::AmbiguousDuplicateMate => "ambiguous_duplicate_mate",
                GroupStatus::MissingMate => "missing_mate",
                GroupStatus::AlignedInput => "aligned_input",
                GroupStatus::UnresolvedLayout => "unresolved_layout",
            });
        inputs.push(PipelineInput {
            input_id: format!("input_{:06}", index + 1),
            relative_path: parts.join("/"),
            kind: match file.kind {
                InputKind::Fastq => "fastq",
                InputKind::Bam => "bam",
                InputKind::Cram => "cram",
            }
            .to_owned(),
            expected_bytes: file.size_bytes,
            proposed_sample: file.proposed_sample.clone(),
            mate: file.mate,
            lane: file.lane.clone(),
            chunk: file.chunk.clone(),
            pair_key: file.pair_key.clone(),
            pairing_status: status.to_owned(),
            pairing_confirmed: false,
        });
    }
    Ok(PipelineManifest {
        schema_version: "1.0.0".to_owned(),
        snapshot_kind: "discovery_size_only".to_owned(),
        inputs,
    })
}

fn portable_root(root: &Path) -> String {
    let value = root.to_string_lossy();
    if cfg!(windows) {
        if let Some(unc) = value.strip_prefix("\\\\?\\UNC\\") {
            return format!("//{}", unc.replace('\\', "/"));
        }
        value
            .strip_prefix("\\\\?\\")
            .unwrap_or(&value)
            .replace('\\', "/")
    } else {
        value.into_owned()
    }
}

fn write_project(
    directory: &Path,
    engine: &str,
    project: &PipelineProject,
    manifest: &PipelineManifest,
    options: &PipelineOptions,
    root: &str,
) -> io::Result<()> {
    fs::create_dir(directory)?;
    fs::create_dir(directory.join("scripts"))?;
    let config = serde_json::json!({"input_root":root,"manifest":"inputs.json","results_dir":"results","cpus":options.cpus,"memory_mib":options.memory_mib,"wall_minutes":options.wall_minutes,"max_parallel_tasks":options.max_parallel_tasks,"compute_sha256":options.compute_sha256});
    write_json(directory.join("config.json"), &config)?;
    write_json(directory.join("inputs.json"), manifest)?;
    write_json(
        directory.join("project.json"),
        &serde_json::json!({"template_version":"1.0.0","engine":engine,"project":project,"pairing_confirmed":false,"analysis_performed":false}),
    )?;
    fs::write(directory.join("inputs.tsv"), review_table(manifest))?;
    fs::write(
        directory.join("scripts/inspect_input.py"),
        include_str!("pipeline_templates/inspect_input.py"),
    )?;
    fs::write(
        directory.join("README.md"),
        include_str!("pipeline_templates/README.md"),
    )?;
    fs::write(
        directory.join(".gitignore"),
        "results/\nwork/\n.nextflow*\n.snakemake/\n__pycache__/\n",
    )?;
    if engine == "nextflow" {
        fs::write(
            directory.join("main.nf"),
            include_str!("pipeline_templates/main.nf"),
        )?;
        fs::write(
            directory.join("nextflow.config"),
            include_str!("pipeline_templates/nextflow.config"),
        )?;
        fs::write(
            directory.join("run.sh"),
            "#!/bin/sh\nset -eu\ncd -- \"$(dirname -- \"$0\")\"\nexport NXF_OFFLINE=true NXF_DISABLE_CHECK_LATEST=true\nexec nextflow run main.nf -params-file config.json -offline \"$@\"\n",
        )?;
    } else {
        fs::write(
            directory.join("Snakefile"),
            include_str!("pipeline_templates/Snakefile"),
        )?;
        fs::write(
            directory.join("run.sh"),
            format!(
                "#!/bin/sh\nset -eu\ncd -- \"$(dirname -- \"$0\")\"\nexec snakemake --snakefile Snakefile --configfile config.json --cores {} \"$@\"\n",
                u32::from(options.cpus) * u32::from(options.max_parallel_tasks)
            ),
        )?;
    }
    Ok(())
}

fn review_table(manifest: &PipelineManifest) -> String {
    let mut out="input_id\trelative_path\tkind\texpected_bytes\tproposed_sample\tmate\tlane\tpairing_status\tpairing_confirmed\n".to_owned();
    for row in &manifest.inputs {
        let fields = [
            row.input_id.clone(),
            row.relative_path.clone(),
            row.kind.clone(),
            row.expected_bytes.to_string(),
            row.proposed_sample.clone(),
            row.mate.map_or_else(String::new, |value| value.to_string()),
            row.lane.clone().unwrap_or_default(),
            row.pairing_status.clone(),
            "false".to_owned(),
        ];
        out.push_str(
            &fields
                .iter()
                .map(|field| {
                    let value = if field.trim_start().starts_with(['=', '+', '-', '@']) {
                        format!("'{field}")
                    } else {
                        field.clone()
                    };
                    format!("\"{}\"", value.replace('"', "\"\""))
                })
                .collect::<Vec<_>>()
                .join("\t"),
        );
        out.push('\n');
    }
    out
}
fn write_json(path: PathBuf, value: &impl Serialize) -> io::Result<()> {
    fs::write(
        path,
        serde_json::to_vec_pretty(value).map_err(io::Error::other)?,
    )
}
fn check_cancel(cancelled: &impl Fn() -> bool) -> io::Result<()> {
    if cancelled() {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Workflow export cancelled before publication.",
        ))
    } else {
        Ok(())
    }
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
