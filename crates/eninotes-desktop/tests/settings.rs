mod common;

use common::{
    TestStore,
    ui::{UiTest, start},
};
use eframe::egui::ThemePreference;
use egui_kittest::kittest::Queryable;
use eninotes_desktop::strings;

fn preference(ui: &UiTest) -> ThemePreference {
    ui.ctx.options(|o| o.theme_preference)
}

#[test]
fn theme_persists() {
    let mut ui = start(TestStore::new());
    assert_eq!(preference(&ui), ThemePreference::System);

    ui.get_by_label_contains(strings::THEME).click();
    ui.run();
    ui.get_by_label(strings::THEME_DARK).click();
    ui.run();
    assert_eq!(preference(&ui), ThemePreference::Dark);

    // Close the app and start it again on the same folder.
    let UiTest {
        harness,
        clock,
        dir,
    } = ui;
    drop(harness);
    let ui = start(TestStore::at(dir, clock));
    assert_eq!(preference(&ui), ThemePreference::Dark);
}
