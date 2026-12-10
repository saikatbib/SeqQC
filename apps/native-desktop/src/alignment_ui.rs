use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc::{Receiver, TryRecvError, sync_channel},
};

use eframe::egui;
use seqqc_engine::alignment::{AlignmentRunRequest, MAX_FILES_PER_RUN, run};
use seqqc_reporting::{AlignmentRunResult, export_alignment_run_with_cancel};

pub enum JobOutput {
    Analysis(Box<AlignmentRunResult>),
    Export(PathBuf),
}
pub struct Completion {
    pub project_id: String,
    pub outcome: Result<JobOutput, String>,
    pub analysis: bool,
    pub cancelled: bool,
}

struct Job {
    analysis: bool,
    project_id: String,
    receiver: Receiver<Result<JobOutput, String>>,
    cancelled: Arc<AtomicBool>,
    progress: Arc<AtomicUsize>,
    total: usize,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct AlignmentWorkspace {
    pub result: Option<AlignmentRunResult>,
    pub status: String,
    selected_file: usize,
    job: Option<Job>,
}

impl AlignmentWorkspace {
    pub fn analysis_running(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.analysis)
    }
    pub fn poll(&mut self, context: &egui::Context) -> Option<Completion> {
        let job = self.job.as_ref()?;
        let outcome = match job.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => { context.request_repaint_after(std::time::Duration::from_millis(75)); return None; }
            Err(TryRecvError::Disconnected) => Err("[SEQ-RUN-008] BAM/CRAM worker stopped unexpectedly. Previous saved results are unchanged.".to_owned()),
        };
        let project_id = job.project_id.clone();
        let analysis = job.analysis;
        let cancelled = job.cancelled.load(Ordering::Relaxed);
        self.job = None;
        Some(Completion {
            project_id,
            outcome,
            analysis,
            cancelled,
        })
    }

    pub fn start(&mut self, project_id: String, request: AlignmentRunRequest) {
        let cancelled = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicUsize::new(0));
        let worker_cancel = Arc::clone(&cancelled);
        let worker_progress = Arc::clone(&progress);
        let total = request.inputs.len();
        let (sender, receiver) = sync_channel(1);
        std::thread::spawn(move || {
            let outcome = run(
                &request,
                || worker_cancel.load(Ordering::Relaxed),
                |done, _| worker_progress.store(done, Ordering::Relaxed),
            )
            .map(|result| JobOutput::Analysis(Box::new(result)))
            .map_err(|error| error.to_string());
            let _ = sender.send(outcome);
        });
        self.job = Some(Job {
            analysis: true,
            project_id,
            receiver,
            cancelled,
            progress,
            total,
        });
        "Reading full BAM/CRAM streams. The last completed report remains available."
            .clone_into(&mut self.status);
    }

    fn export(&mut self, project_id: String, directory: PathBuf) {
        let Some(result) = self.result.clone() else {
            return;
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancelled);
        let (sender, receiver) = sync_channel(1);
        std::thread::spawn(move || {
            let outcome = export_alignment_run_with_cancel(&result, &directory, || {
                worker_cancel.load(Ordering::Relaxed)
            })
            .map(JobOutput::Export)
            .map_err(|error| error.to_string());
            let _ = sender.send(outcome);
        });
        self.job = Some(Job {
            analysis: false,
            project_id,
            receiver,
            cancelled,
            progress: Arc::new(AtomicUsize::new(0)),
            total: 1,
        });
        "Preparing the standalone export folder…".clone_into(&mut self.status);
    }

    /// Returns true when a new analysis is requested by the user.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        project_id: Option<&str>,
        alignment_files: usize,
    ) -> bool {
        ui.heading("BAM/CRAM descriptive QC");
        ui.label("Full-stream BAM/CRAM record and flag metrics, independently per file. Primary records exclude secondary and supplementary alignments.");
        ui.label("Includes MAPQ, clipping, insert-size and coverage profiles. Coverage requires coordinate order and declared header territory. Duplicate flags are supplied evidence; no aligner or biological pass/fail classification is run.");
        let mut requested = false;
        ui.horizontal_wrapped(|ui| {
            let ready = self.job.is_none()
                && project_id.is_some()
                && (1..=MAX_FILES_PER_RUN).contains(&alignment_files);
            requested = ui
                .add_enabled(ready, egui::Button::new("Run per-file BAM/CRAM metrics"))
                .clicked();
            ui.label(format!(
                "{alignment_files} BAM/CRAM files discovered · maximum {MAX_FILES_PER_RUN} per run"
            ));
            if ui
                .add_enabled(
                    self.job.is_some(),
                    egui::Button::new("Cancel BAM/CRAM task"),
                )
                .clicked()
                && let Some(job) = &self.job
            {
                job.cancelled.store(true, Ordering::Relaxed);
                "Cancelling; no incomplete report will be committed.".clone_into(&mut self.status);
            }
        });
        if let Some(job) = &self.job {
            ui.spinner();
            ui.label(format!(
                "{} of {} files processed",
                job.progress.load(Ordering::Relaxed),
                job.total
            ));
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        if project_id.is_none() {
            ui.label("Open an encrypted project, then discover its input folder to begin.");
        }
        if self.result.is_some() {
            self.result_ui(ui);
            ui.label(
                "Exports contain file names and paths. Choose an appropriate local export folder.",
            );
            if ui
                .add_enabled(
                    self.job.is_none(),
                    egui::Button::new("Export saved BAM/CRAM report…"),
                )
                .clicked()
                && let Some(directory) = rfd::FileDialog::new()
                    .set_title("Choose BAM/CRAM report export parent folder")
                    .pick_folder()
                && let Some(project_id) = project_id
            {
                self.export(project_id.to_owned(), directory);
            }
        }
        requested
    }

    fn result_ui(&mut self, ui: &mut egui::Ui) {
        let result = self.result.as_ref().expect("result present");
        ui.separator();
        ui.heading("Last completed BAM/CRAM run");
        ui.label(format!(
            "{} · {} files · {}",
            result.report.assay,
            result.sources.len(),
            result.report.generated_at
        ));
        ui.label("The saved report reflects its recorded input folder and settings, including after project settings change.");
        ui.label(format!("Source folder: {}", result.report.input_root));
        if result.sources.is_empty() {
            return;
        }

        self.selected_file = self.selected_file.min(result.sources.len() - 1);
        egui::ComboBox::from_id_salt("alignment_result_file")
            .selected_text(format!(
                "Input: {}",
                result.sources[self.selected_file].relative_path
            ))
            .show_ui(ui, |ui| {
                for (index, source) in result.sources.iter().enumerate() {
                    ui.selectable_value(&mut self.selected_file, index, &source.relative_path);
                }
            });
        let source = &result.sources[self.selected_file];
        crate::profile_ui::show(ui, &result.report, &source.artifact_id);
        egui::ScrollArea::horizontal()
            .id_salt("alignment_metrics_horizontal")
            .show(ui, |ui| {
                egui::Grid::new("alignment_metrics")
                    .striped(true)
                    .show(ui, |ui| {
                        ui.strong("Metric");
                        ui.strong("Value");
                        ui.strong("Unit");
                        ui.end_row();
                        for metric in result
                            .report
                            .metrics
                            .iter()
                            .filter(|metric| metric.scope.id == source.artifact_id)
                        {
                            ui.label(
                                metric
                                    .label
                                    .strip_prefix(&format!("{} · ", source.relative_path))
                                    .unwrap_or(&metric.label),
                            )
                            .on_hover_text(&metric.explanation);
                            ui.label(if metric.value_type == "integer" {
                                format!("{:.0}", metric.value)
                            } else {
                                format!("{:.6}", metric.value)
                            });
                            ui.label(&metric.unit);
                            ui.end_row();
                        }
                    });
            });
        for finding in result
            .report
            .findings
            .iter()
            .filter(|finding| finding.scope.id == source.artifact_id)
        {
            ui.label(format!(
                "{}: {}",
                finding.status.label(),
                finding.observation
            ));
        }
        ui.collapsing("Method, source integrity, and limitations", |ui| {
            ui.label(format!(
                "Raw input: {} bytes · {}",
                source.bytes, source.sha256
            ));
            ui.label(format!("Report digest: {}", result.report.content_digest));
            for method in &result.report.methods {
                ui.label(format!("{} {}", method.id, method.version));
            }
            for limitation in &result.report.limitations {
                ui.label(limitation);
            }
        });
    }
}
