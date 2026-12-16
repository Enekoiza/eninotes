//! The search results, with the matches highlighted (FR-SR-03).

use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};

use super::{Fragment, HitRow, MainWindow, View};
use crate::{app::App, store, strings};

/// The rows are only replaced when the results change, so that the focused one
/// keeps the keyboard while the app redraws for something else.
pub(super) fn render(window: &MainWindow, app: &App, shown: &mut Vec<store::SearchHit>) {
    window.set_searching(!app.query.is_empty() && app.trash.is_none());
    window.set_only_current(app.only_current);
    if shown.len() == app.hits.len() && shown.iter().zip(&app.hits).all(|(a, b)| same(a, b)) {
        return;
    }
    let rows: Vec<HitRow> = app.hits.iter().map(row).collect();
    window.set_hits(ModelRc::new(VecModel::from(rows)));
    shown.clone_from(&app.hits);
}

fn same(a: &store::SearchHit, b: &store::SearchHit) -> bool {
    a.note_id == b.note_id
        && a.notebook_name == b.notebook_name
        && a.title == b.title
        && a.snippet == b.snippet
}

fn row(hit: &store::SearchHit) -> HitRow {
    let plain: String = hit.title.iter().map(|f| f.text.as_str()).collect();
    let title = if plain.is_empty() {
        vec![fragment(strings::UNTITLED, false)]
    } else {
        fragments(&hit.title)
    };
    let plain = if plain.is_empty() {
        strings::UNTITLED
    } else {
        &plain
    };
    HitRow {
        label: strings::result_label(plain, &hit.notebook_name).into(),
        notebook: one_line(&format!("  ·  {}", hit.notebook_name)),
        title: ModelRc::new(VecModel::from(title)),
        snippet: ModelRc::new(VecModel::from(fragments(&hit.snippet))),
    }
}

fn fragments(of: &[store::Fragment]) -> Vec<Fragment> {
    of.iter().map(|f| fragment(&f.text, f.matched)).collect()
}

fn fragment(text: &str, matched: bool) -> Fragment {
    Fragment {
        text: one_line(text),
        matched,
    }
}

/// Each fragment is a text of its own, whose outer spaces would not count
/// towards its width unless they are non-breaking ones.
fn one_line(text: &str) -> SharedString {
    text.replace([' ', '\n', '\r', '\t'], "\u{a0}").into()
}

pub(super) fn connect(window: &MainWindow, view: &Rc<View>) {
    let this = view.clone();
    window.on_open_result(move |index| {
        this.change(|app| {
            let hit = usize::try_from(index).ok().and_then(|i| app.hits.get(i));
            if let Some((notebook, note)) = hit.map(|h| (h.notebook_id, h.note_id)) {
                app.open_result(notebook, note);
            }
        });
    });
    let this = view.clone();
    window.on_search_only_current(move |on| {
        this.change(|app| {
            app.only_current = on;
            app.search_changed();
        });
    });
}
