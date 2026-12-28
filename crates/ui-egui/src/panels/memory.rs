use super::{SoundApp, Ui, json, mono};
use crate::typed::{self, Owner};

/// A memory location as its row shows it.
struct Row {
    id: localsound_model::MarkerId,
    number: u32,
    name: String,
    at: String,
    length: String,
    kind: &'static str,
}

/// One recallable memory-location row: number button, editable name, time, length, kind and delete.
fn memory_location_row(app: &mut SoundApp, ui: &mut Ui, row: &Row) {
    let n = row.number;
    if ui.button(n.to_string()).on_hover_text("Recall").clicked() {
        let _ = app.run("markers.recall", json!({"number": n}));
    }
    typed::field(app, ui, Owner::Marker(row.id), &row.name, "Name", Some(140.0));
    ui.label(egui::RichText::new(&row.at).font(mono(11.0)));
    ui.label(egui::RichText::new(&row.length).font(mono(11.0)));
    ui.label(row.kind);
    if crate::widgets::close_button(ui, "Delete marker").clicked() {
        let _ = app.run("markers.delete", json!({"number": n}));
    }
    ui.end_row();
}

pub(crate) fn memory_locations(app: &mut SoundApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        if ui.button("+ Marker").clicked() {
            let _ = app.run("markers.add", json!({}));
        }
        if ui.button("+ Selection").clicked() {
            let _ = app.run("markers.add", json!({"kind": "selection"}));
        }
    });
    let rows: Vec<Row> = {
        let s = app.engine.session();
        let f = |x: i64| s.format_position(x, s.edit.main_counter);
        s.markers
            .iter()
            .map(|m| {
                let kind = match m.kind {
                    localsound_model::MarkerKind::Marker => "marker",
                    localsound_model::MarkerKind::Selection => "selection",
                    localsound_model::MarkerKind::None => "none",
                };
                let length = if m.kind == localsound_model::MarkerKind::Selection { f(m.end - m.start) } else { String::new() };
                Row { id: m.id, number: m.number, name: m.name.clone(), at: f(m.start), length, kind }
            })
            .collect()
    };
    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Grid::new("mem_grid").striped(true).num_columns(6).show(ui, |ui| {
            for h in ["#", "Name", "Location", "Length", "Type", ""] {
                ui.label(egui::RichText::new(h).strong());
            }
            ui.end_row();
            for row in &rows {
                memory_location_row(app, ui, row);
            }
        });
    });
}
