//! Local native charts and virtualized exact profile tables.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)] // Display coordinates only; canonical values remain intact.
use eframe::egui::{self, Stroke, pos2, vec2};
use seqqc_reporting::CanonicalReport;

pub fn show(ui: &mut egui::Ui, report: &CanonicalReport, scope: &str) {
    let profiles = report
        .profiles
        .iter()
        .filter(|profile| profile.scope.id == scope)
        .collect::<Vec<_>>();
    if profiles.is_empty() {
        return;
    }
    egui::CollapsingHeader::new("Distributions and positional profiles")
        .id_salt(scope)
        .default_open(cfg!(feature = "qualification"))
        .show(ui, |ui| {
            let id = ui.make_persistent_id(("qc_profile", scope));
            let mut selected = ui
                .ctx()
                .data_mut(|data| data.get_temp::<usize>(id))
                .unwrap_or(0)
                .min(profiles.len() - 1);
            egui::ComboBox::from_id_salt(id)
                .selected_text(&profiles[selected].label)
                .show_ui(ui, |ui| {
                    for (index, profile) in profiles.iter().enumerate() {
                        ui.selectable_value(&mut selected, index, &profile.label);
                    }
                });
            ui.ctx().data_mut(|data| data.insert_temp(id, selected));
            let profile = profiles[selected];
            ui.label(&profile.definition);
            ui.label(format!(
                "x: {} · y: {} · {} observed bins",
                profile.x_unit,
                profile.y_unit,
                profile.points.len()
            ));
            plot(ui, profile);
            ui.label(
                "Linear axes. Exact values and observation counts are below and in the exports.",
            );
            ui.collapsing("Exact profile values", |ui| {
                egui::ScrollArea::vertical()
                    .max_height(250.0)
                    .id_salt(("profile_rows", scope, selected))
                    .show_rows(
                        ui,
                        ui.text_style_height(&egui::TextStyle::Body) + 4.0,
                        profile.points.len(),
                        |ui, range| {
                            for index in range {
                                let point = &profile.points[index];
                                ui.monospace(format!(
                                    "{}   {:.6}   n={}",
                                    point.x, point.value, point.observations
                                ));
                            }
                        },
                    );
            });
        });
}

fn plot(ui: &mut egui::Ui, profile: &seqqc_reporting::ReportProfile) {
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width().min(950.0), 220.0),
        egui::Sense::hover(),
    );
    let plot = rect.shrink2(vec2(56.0, 22.0));
    let painter = ui.painter_at(rect);
    let color = series_color(ui.visuals().dark_mode);
    let axis = ui.visuals().text_color();
    painter.line_segment(
        [plot.left_bottom(), plot.right_bottom()],
        Stroke::new(1.0, axis),
    );
    painter.line_segment(
        [plot.left_bottom(), plot.left_top()],
        Stroke::new(1.0, axis),
    );
    let minimum = 0.0;
    let maximum = profile
        .points
        .last()
        .map_or(1.0, |p| p.x as f64)
        .max(minimum + 1.0);
    let ymax = profile
        .points
        .iter()
        .map(|p| p.value)
        .fold(0.0_f64, f64::max)
        .max(1.0);
    let mut previous: Option<egui::Pos2> = None;
    for point in &profile.points {
        let x =
            plot.left() + ((point.x as f64 - minimum) / (maximum - minimum)) as f32 * plot.width();
        let y = plot.bottom() - (point.value / ymax) as f32 * plot.height();
        let position = pos2(x, y);
        if profile.y_unit == "count" {
            painter.line_segment([pos2(x, plot.bottom()), position], Stroke::new(2.0, color));
        } else {
            if let Some(last) = previous {
                if profile.id.ends_with(".cumulative") {
                    painter.line_segment([last, pos2(x, last.y)], Stroke::new(1.5, color));
                    painter.line_segment([pos2(x, last.y), position], Stroke::new(1.5, color));
                } else {
                    painter.line_segment([last, position], Stroke::new(1.5, color));
                }
            }
            painter.circle_filled(position, 1.5, color);
            previous = Some(position);
        }
    }
    for (position, anchor, text) in [
        (plot.left_top(), egui::Align2::RIGHT_TOP, axis_label(ymax)),
        (
            plot.left_bottom(),
            egui::Align2::RIGHT_BOTTOM,
            "0".to_owned(),
        ),
        (
            plot.left_bottom(),
            egui::Align2::LEFT_TOP,
            format!("{minimum:.0}"),
        ),
        (
            plot.right_bottom(),
            egui::Align2::RIGHT_TOP,
            format!("{maximum:.0}"),
        ),
    ] {
        painter.text(
            position,
            anchor,
            text,
            egui::FontId::proportional(11.0),
            axis,
        );
    }
}

pub(super) fn series_color(dark: bool) -> egui::Color32 {
    if dark {
        egui::Color32::from_rgb(72, 216, 209)
    } else {
        egui::Color32::from_rgb(0, 104, 110)
    }
}
fn axis_label(value: f64) -> String {
    if value >= 10_000.0 {
        format!("{value:.1e}")
    } else {
        format!("{value:.3}")
    }
}
