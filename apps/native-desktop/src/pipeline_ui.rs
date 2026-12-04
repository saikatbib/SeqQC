//! Reversible, background export of workflow starter projects.
use eframe::egui;
use seqqc_discovery::DiscoveryResult;
use seqqc_execution::pipelines::{PipelineOptions, PipelineProject, export_pipeline_projects};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, sync_channel},
    },
    time::Duration,
};

struct Job {
    project_id: String,
    cancelled: Arc<AtomicBool>,
    receiver: Receiver<Result<PathBuf, String>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

pub struct Completion {
    pub project_id: String,
    pub outcome: Result<PathBuf, String>,
}

#[derive(Default)]
pub struct PipelineWorkspace {
    options: PipelineOptions,
    execution_root: String,
    pub status: String,
    job: Option<Job>,
}

impl PipelineWorkspace {
    pub fn ui(&mut self, ui: &mut egui::Ui, has_project: bool, files: usize) -> bool {
        ui.heading("Workflow starter projects");
        ui.label("Generate runnable Nextflow and Snakemake projects from the current input scan, including nested folders and FASTQ, BAM and CRAM files.");
        ui.label("The starters check file presence and size, with optional SHA-256. Add your own scientific analysis modules; pairing proposals are preserved for review.");
        let mut requested = false;
        ui.add_enabled_ui(self.job.is_none(),|ui| {
            ui.horizontal_wrapped(|ui| { ui.checkbox(&mut self.options.nextflow,"Nextflow");ui.checkbox(&mut self.options.snakemake,"Snakemake"); });
            ui.add_space(8.0);
            egui::Grid::new("pipeline_options").show(ui,|ui| {
                ui.label("CPUs per task");ui.add(egui::DragValue::new(&mut self.options.cpus).range(1..=256));ui.end_row();
                ui.label("Memory per task (MiB)");ui.add(egui::DragValue::new(&mut self.options.memory_mib).range(128..=1_048_576));ui.end_row();
                ui.label("Wall time per task (minutes)");ui.add(egui::DragValue::new(&mut self.options.wall_minutes).range(1..=10_080));ui.end_row();
                ui.label("Maximum parallel tasks");ui.add(egui::DragValue::new(&mut self.options.max_parallel_tasks).range(1..=128));ui.end_row();
            });
            ui.checkbox(&mut self.options.compute_sha256,"Compute SHA-256 when the pipeline runs (reads each entire file)");
            ui.add_space(8.0);
            let label=ui.label("Input folder on the execution host (optional)");
            ui.add(egui::TextEdit::singleline(&mut self.execution_root).hint_text("Leave blank to use the discovered folder")).labelled_by(label.id);
            ui.label("For WSL or a server, enter the mounted path as it appears there, such as /mnt/d/data/fastq or /data/project. Sequencing files are not copied into the export.");
            ui.add_space(10.0);
            let enabled=has_project && (1..=100_000).contains(&files) && (self.options.nextflow||self.options.snakemake);
            requested=ui.add_enabled(enabled,egui::Button::new("Generate starter projects…")).clicked();
            ui.label(format!("{files} discovered files in the current scan"));
            if !has_project { ui.label("Open an encrypted project first."); }
            else if files==0 { ui.label("Scan an input folder in Input discovery to enable generation."); }
            else if files>100_000 { ui.label("Choose a folder with at most 100,000 supported files."); }
            else if !(self.options.nextflow||self.options.snakemake) { ui.label("Select at least one workflow engine."); }
        });
        if let Some(job) = &self.job {
            ui.spinner();
            if ui.button("Cancel workflow export").clicked() {
                job.cancelled.store(true, Ordering::Relaxed);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(75));
        }
        ui.label("Exported projects contain readable file locations, project settings and sample-name proposals. Choose an appropriate destination. No engine is launched by this action.");
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        requested
    }

    pub fn start(&mut self, project: PipelineProject, discovery: DiscoveryResult, parent: PathBuf) {
        let mut options = self.options.clone();
        options.execution_root = if self.execution_root.trim().is_empty() {
            None
        } else {
            Some(self.execution_root.clone())
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker = Arc::clone(&cancelled);
        let (sender, receiver) = sync_channel(1);
        let project_id = project.project_id.clone();
        std::thread::spawn(move || {
            let result = export_pipeline_projects(&project, &discovery, &options, &parent, || {
                worker.load(Ordering::Relaxed)
            })
            .map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
        self.job = Some(Job {
            project_id,
            cancelled,
            receiver,
        });
        "Preparing workflow starter projects…".clone_into(&mut self.status);
    }

    pub fn poll(&mut self, context: &egui::Context) -> Option<Completion> {
        let job = self.job.as_ref()?;
        let outcome = match job.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                context.request_repaint_after(Duration::from_millis(75));
                return None;
            }
            Err(TryRecvError::Disconnected) => {
                Err("Workflow export stopped unexpectedly.".to_owned())
            }
        };
        let project_id = job.project_id.clone();
        self.job = None;
        Some(Completion {
            project_id,
            outcome,
        })
    }
}
