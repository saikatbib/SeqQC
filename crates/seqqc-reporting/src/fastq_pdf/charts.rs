//! Visual summaries with explicit denominators and preserved missingness.
// Integer-to-float conversions below position bounded chart rows, not scientific values.
#![allow(clippy::cast_precision_loss)]
use super::layout::{Document, Font, MUTED, NAVY, TEAL, wrap};
use crate::{CanonicalReport, FastqOverviewRow};

const BLUE: &str = "0.26 0.49 0.69";
const COLORS: [&str; 4] = [TEAL, BLUE, "0.76 0.54 0.18", "0.52 0.35 0.58"];
const X: f64 = 214.0;
const PLOT: f64 = 245.0;

pub(super) fn pages(doc: &mut Document, report: &CanonicalReport, rows: &[FastqOverviewRow]) {
    quality(doc, rows);
    lengths(doc, report, rows);
    composition(doc, report, rows);
}

fn name(row: &FastqOverviewRow, index: usize, width: f64) -> String {
    if wrap(&row.filename, width, 8.2, Font::Bold).len() > 1 {
        format!("File {} (see overview)", index + 1)
    } else {
        row.filename.clone()
    }
}

fn percent(value: Option<f64>) -> String {
    value.map_or_else(
        || "n/a".to_owned(),
        |value| format!("{:.2}%", value * 100.0),
    )
}
fn fraction(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
}

fn quality(doc: &mut Document, rows: &[FastqOverviewRow]) {
    doc.page("Quality & read length");
    doc.paragraph("Q20 and Q30 are inclusive fractions of all base positions. Q30 is a subset of Q20; the bars share a 0-100% scale. No acceptance thresholds are applied.", 8.5, Font::Body, MUTED);
    doc.section("01 / Base-quality comparison");
    for (index, row) in rows.iter().enumerate() {
        if doc.ensure(if index + 1 == rows.len() { 48.0 } else { 39.0 }) {
            doc.paragraph(
                "Base-quality comparison (continued)",
                10.0,
                Font::Bold,
                NAVY,
            );
        }
        doc.text(
            42.0,
            doc.y - 10.0,
            8.2,
            Font::Body,
            NAVY,
            &name(row, index, 165.0),
        );
        for (offset, label, value, color) in [
            (0.0, "Q20", fraction(row.q20), TEAL),
            (11.0, "Q30", fraction(row.q30), BLUE),
        ] {
            doc.rect(X, doc.y - offset - 6.0, PLOT, 6.0, "0.95 0.97 0.98");
            if let Some(value) = value {
                doc.rect(X, doc.y - offset - 6.0, PLOT * value, 6.0, color);
            }
            doc.text(
                468.0,
                doc.y - offset - 5.0,
                8.0,
                Font::Body,
                color,
                &format!("{label} {}", percent(value)),
            );
        }
        doc.gap(30.0);
    }
    axis(doc, 100.0);
}

fn metric(report: &CanonicalReport, row: &FastqOverviewRow, id: &str) -> Option<f64> {
    report
        .metrics
        .iter()
        .find(|metric| metric.scope == row.scope && metric.id == id)
        .map(|metric| metric.value)
}

fn range(report: &CanonicalReport, row: &FastqOverviewRow) -> Option<(f64, f64, f64)> {
    let low = metric(report, row, "fastq.read_length.minimum")?;
    let high = metric(report, row, "fastq.read_length.maximum")?;
    let mean = row.mean_length?;
    [low, high, mean]
        .iter()
        .all(|value| value.is_finite() && *value >= 0.0)
        .then_some(())?;
    (low <= mean && mean <= high).then_some((low, high, mean))
}

fn lengths(doc: &mut Document, report: &CanonicalReport, rows: &[FastqOverviewRow]) {
    doc.ensure(120.0);
    doc.section("02 / Read-length ranges");
    doc.paragraph("Line = minimum to maximum; dot = mean. Values are per file and measured in bases (bp). Missing lengths are shown as n/a.", 8.5, Font::Body, MUTED);
    let maximum = rows
        .iter()
        .filter_map(|row| range(report, row).map(|(_, high, _)| high))
        .fold(0.0, f64::max);
    let step = if maximum > 50.0 {
        50.0
    } else if maximum > 10.0 {
        10.0
    } else {
        1.0
    };
    let rounded = (maximum / step).ceil().max(1.0) * step;
    let upper = if rounded.is_finite() {
        rounded
    } else {
        maximum
    };
    for (index, row) in rows.iter().enumerate() {
        if doc.ensure(if index + 1 == rows.len() { 41.0 } else { 34.0 }) {
            doc.paragraph("Read-length ranges (bp, continued)", 10.0, Font::Bold, NAVY);
        }
        let y = doc.y - 5.0;
        doc.text(42.0, y, 8.2, Font::Body, NAVY, &name(row, index, 165.0));
        doc.line((X, y + 2.0), (X + PLOT, y + 2.0), "0.87 0.91 0.93", 0.5);
        if let Some((low, high, mean)) = range(report, row) {
            doc.line(
                (X + PLOT * (low / upper), y + 2.0),
                (X + PLOT * (high / upper), y + 2.0),
                TEAL,
                2.0,
            );
            for value in [low, high] {
                doc.line(
                    (X + PLOT * (value / upper), y - 2.0),
                    (X + PLOT * (value / upper), y + 6.0),
                    TEAL,
                    0.8,
                );
            }
            doc.sector(
                (X + PLOT * (mean / upper), y + 2.0),
                3.0,
                0.0,
                std::f64::consts::TAU,
                NAVY,
            );
            let label = format!("{low:.0}-{high:.0} | {mean:.2}");
            let label = if wrap(&label, 85.0, 7.8, Font::Body).len() > 1 {
                "see details"
            } else {
                &label
            };
            doc.text(468.0, y, 7.8, Font::Body, NAVY, label);
        } else {
            doc.text(468.0, y, 8.0, Font::Body, MUTED, "n/a");
        }
        doc.gap(23.0);
    }
    axis(doc, upper);
    doc.paragraph("Right-hand labels show min-max | mean, or refer to file details for long values. File keys follow the overview order.",7.5,Font::Body,MUTED);
}

fn axis(doc: &mut Document, upper: f64) {
    doc.ensure(18.0);
    for (ratio, label) in [
        (0.0, "0".to_owned()),
        (0.5, format!("{}", upper / 2.0)),
        (1.0, format!("{upper:.0}")),
    ] {
        doc.text(
            X + PLOT * ratio - 3.0,
            doc.y - 2.0,
            7.0,
            Font::Body,
            MUTED,
            &label,
        );
    }
    doc.gap(17.0);
}

fn composition_values(values: [Option<f64>; 4]) -> Option<[f64; 4]> {
    let values = [
        fraction(values[0])?,
        fraction(values[1])?,
        fraction(values[2])?,
        fraction(values[3])?,
    ];
    ((values.iter().sum::<f64>() - 1.0).abs() <= 1e-9).then_some(values)
}

fn composition(doc: &mut Document, report: &CanonicalReport, rows: &[FastqOverviewRow]) {
    doc.page("Called-base composition");
    doc.paragraph("Each donut shows A/C/G/T only, using called A/C/G/T positions as the denominator. N is reported separately against all sequence positions. Other IUPAC ambiguities are excluded from the donuts.",8.5,Font::Body,MUTED);
    for (pair, chunk) in rows.chunks(2).enumerate() {
        doc.ensure(146.0);
        let top = doc.y;
        for (column, row) in chunk.iter().enumerate() {
            let x = 42.0 + column as f64 * 261.5;
            doc.rect(x, top - 135.0, 249.5, 135.0, "0.96 0.98 0.985");
            doc.text(
                x + 9.0,
                top - 16.0,
                8.2,
                Font::Bold,
                NAVY,
                &name(row, pair * 2 + column, 230.0),
            );
            let center = (x + 53.0, top - 71.0);
            let values = composition_values(
                ["a", "c", "g", "t"]
                    .map(|base| metric(report, row, &format!("fastq.base.{base}_fraction"))),
            );
            if let Some(values) = values {
                let mut angle = std::f64::consts::FRAC_PI_2;
                for (index, value) in values.iter().enumerate() {
                    if *value > 0.0 {
                        doc.sector(
                            center,
                            35.0,
                            angle,
                            value * std::f64::consts::TAU,
                            COLORS[index],
                        );
                    }
                    angle += value * std::f64::consts::TAU;
                }
            } else {
                doc.sector(center, 35.0, 0.0, std::f64::consts::TAU, "0.86 0.9 0.92");
            }
            doc.sector(center, 21.0, 0.0, std::f64::consts::TAU, "1 1 1");
            doc.text(
                center.0 - 13.0,
                center.1 - 3.0,
                9.0,
                Font::Bold,
                NAVY,
                if values.is_some() { "ACGT" } else { "n/a" },
            );
            for (index, base) in ["A", "C", "G", "T"].iter().enumerate() {
                let y = top - 41.0 - index as f64 * 15.0;
                doc.rect(x + 105.0, y - 1.0, 7.0, 7.0, COLORS[index]);
                doc.text(
                    x + 119.0,
                    y,
                    9.0,
                    Font::Body,
                    NAVY,
                    &format!("{base} {}", percent(values.map(|values| values[index]))),
                );
            }
            doc.text(
                x + 9.0,
                top - 121.0,
                8.0,
                Font::Body,
                MUTED,
                &format!(
                    "GC {} | N {}",
                    percent(fraction(row.gc)),
                    percent(fraction(row.n))
                ),
            );
        }
        doc.y = top - 146.0;
    }
    doc.paragraph("Values are rounded to two decimals. Undefined or incomplete called-base fractions are shown as n/a; no composition is inferred or substituted.",7.5,Font::Body,MUTED);
}

#[cfg(test)]
mod tests {
    use super::composition_values;
    #[test]
    fn donuts_require_complete_fractions_with_a_shared_denominator() {
        assert_eq!(composition_values([Some(0.25); 4]), Some([0.25; 4]));
        assert!(composition_values([None, Some(0.25), Some(0.25), Some(0.25)]).is_none());
        assert!(composition_values([Some(0.0); 4]).is_none());
        assert!(composition_values([Some(0.5); 4]).is_none());
        assert!(composition_values([Some(f64::NAN); 4]).is_none());
    }
}
