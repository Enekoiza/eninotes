//! The rendered preview of a note in the Slint window.
mod common;

use common::shell::shell;
use eninotes_desktop::slint_ui::{BlockKind, PreviewBlock, SlintApp};
use slint::Model;

/// The blocks shown for `body`, typed into the second note.
fn preview(body: &str) -> (SlintApp, tempfile::TempDir, Vec<PreviewBlock>) {
    let (shell, dir) = shell();
    shell.window().invoke_open_card(1);
    shell.window().invoke_body_edited(body.into());
    shell.window().invoke_show_preview(true);
    let blocks = shell.window().get_preview_blocks().iter().collect();
    (shell, dir, blocks)
}

#[test]
fn each_block_is_shown_by_kind() {
    let (_shell, _dir, blocks) =
        preview("## Apartado\n\nTexto\n\n```\nls\n```\n\n> cita\n\n---\n\n<p>x</p>");
    let kinds: Vec<_> = blocks.iter().map(|block| block.kind).collect();
    assert_eq!(
        kinds,
        [
            BlockKind::Title,
            BlockKind::Heading,
            BlockKind::Text,
            BlockKind::Code,
            BlockKind::Quote,
            BlockKind::Rule,
            BlockKind::Plain
        ]
    );
    assert_eq!(blocks[0].text, "Segunda");
    assert_eq!(blocks[1].level, 2);
    assert_eq!(blocks[3].text, "ls");
    assert_eq!(blocks[6].text, "<p>x</p>");
}

#[test]
fn a_broken_block_does_not_turn_the_note_plain() {
    let (_shell, _dir, blocks) = preview("**bien**\n\n![x](y.png)");
    assert_eq!(
        blocks[1].styled,
        slint::StyledText::from_markdown("**bien**").unwrap()
    );
    assert_eq!(blocks[2].kind, BlockKind::Plain);
}
