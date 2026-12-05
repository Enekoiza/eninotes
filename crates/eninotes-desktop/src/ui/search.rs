//! Search results, with the matches highlighted (FR-SR-03).

use eframe::egui::{Button, FontId, ScrollArea, TextFormat, Ui, Visuals, text::LayoutJob, vec2};

use crate::{
    app::App,
    store::{Fragment, SearchHit},
    strings,
};

pub fn show(app: &mut App, ui: &mut Ui) {
    if app.hits.is_empty() {
        ui.label(strings::NO_RESULTS);
        return;
    }
    let mut chosen = None;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for hit in &app.hits {
            let button = Button::new(describe(hit, ui.visuals()))
                .wrap()
                .min_size(vec2(ui.available_width(), 0.0));
            let response = ui.add(button);
            let title = plain(&hit.title);
            let label = strings::result_label(or_untitled(&title), &hit.notebook_name);
            ui.ctx()
                .accesskit_node_builder(response.id, |n| n.set_label(label));
            if response.clicked() {
                chosen = Some((hit.notebook_id, hit.note_id));
            }
        }
    });
    if let Some((notebook, note)) = chosen {
        app.open_result(notebook, note);
        ui.ctx().request_repaint();
    }
}

fn plain(fragments: &[Fragment]) -> String {
    fragments.iter().map(|f| f.text.as_str()).collect()
}

fn or_untitled(title: &str) -> &str {
    if title.is_empty() {
        strings::UNTITLED
    } else {
        title
    }
}

/// Title and notebook, then the snippet underneath.
fn describe(hit: &SearchHit, visuals: &Visuals) -> LayoutJob {
    let mut job = LayoutJob::default();
    let title = FontId::proportional(16.0);
    let body = FontId::proportional(13.0);
    if hit.title.is_empty() {
        append(&mut job, strings::UNTITLED, &title, false, visuals);
    }
    for fragment in &hit.title {
        append(&mut job, &fragment.text, &title, fragment.matched, visuals);
    }
    let notebook = format!("  ·  {}\n", hit.notebook_name);
    append(&mut job, &notebook, &body, false, visuals);
    for fragment in &hit.snippet {
        // One line per result keeps the list even.
        let text = fragment.text.replace('\n', " ");
        append(&mut job, &text, &body, fragment.matched, visuals);
    }
    job
}

fn append(job: &mut LayoutJob, text: &str, font: &FontId, matched: bool, visuals: &Visuals) {
    let mut format = TextFormat {
        font_id: font.clone(),
        color: visuals.text_color(),
        ..Default::default()
    };
    if matched {
        format.background = visuals.selection.bg_fill;
        format.color = visuals.selection.stroke.color;
    }
    job.append(text, 0.0, format);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matched_fragments_are_highlighted() {
        let fragment = |text: &str, matched| Fragment {
            text: text.to_owned(),
            matched,
        };
        let hit = SearchHit {
            note_id: uuid::Uuid::nil(),
            notebook_id: uuid::Uuid::nil(),
            notebook_name: "Entrada".to_owned(),
            title: vec![fragment("Informe", true)],
            snippet: vec![fragment("un ", false), fragment("informe", true)],
        };
        let visuals = Visuals::dark();
        let job = describe(&hit, &visuals);
        let highlighted: Vec<&str> = job
            .sections
            .iter()
            .filter(|s| s.format.background == visuals.selection.bg_fill)
            .map(|s| &job.text[s.byte_range.start.0..s.byte_range.end.0])
            .collect();
        assert_eq!(highlighted, ["Informe", "informe"]);
    }
}
