use crate::{CanonicalReport, escape_html, quote_delimited};
use std::{
    fmt::Write as _,
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};

pub(super) fn write_tables(report: &CanonicalReport, directory: &Path) -> io::Result<()> {
    for (name, delimiter) in [("profiles.csv", ','), ("profiles.tsv", '\t')] {
        let mut file = BufWriter::new(File::create(directory.join(name))?);
        writeln!(
            file,
            "profile_id{delimiter}label{delimiter}artifact_id{delimiter}x_unit{delimiter}y_unit{delimiter}x{delimiter}value{delimiter}observations{delimiter}definition"
        )?;
        for profile in &report.profiles {
            for point in &profile.points {
                let fields = [
                    profile.id.clone(),
                    profile.label.clone(),
                    profile.scope.id.clone(),
                    profile.x_unit.clone(),
                    profile.y_unit.clone(),
                    point.x.to_string(),
                    point.value.to_string(),
                    point.observations.to_string(),
                    profile.definition.clone(),
                ];
                let row = fields
                    .iter()
                    .enumerate()
                    .map(|(index, value)| {
                        let safe = if !(5..=7).contains(&index)
                            && value.trim_start().starts_with(['=', '+', '-', '@'])
                        {
                            format!("'{value}")
                        } else {
                            value.clone()
                        };
                        quote_delimited(&safe, delimiter)
                    })
                    .collect::<Vec<_>>()
                    .join(&delimiter.to_string());
                writeln!(file, "{row}")?;
            }
        }
        file.flush()?;
    }
    Ok(())
}
pub(super) fn html(report: &CanonicalReport) -> String {
    let mut output = String::new();
    // Stay inside the enclosing metric table's tbody; each profile is one row.
    for profile in &report.profiles {
        let _ = write!(
            output,
            "<tr><td colspan=4><details><summary>{}</summary><p>{}</p><table><thead><tr><th>{}</th><th>{}</th><th>Observations</th></tr></thead><tbody>",
            escape_html(&profile.label),
            escape_html(&profile.definition),
            escape_html(&profile.x_unit),
            escape_html(&profile.y_unit)
        );
        for point in &profile.points {
            let _ = write!(
                output,
                "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                point.x, point.value, point.observations
            );
        }
        output.push_str("</tbody></table></details></td></tr>");
    }
    output
}
