use notum_diagnostics::FileId;
use notum_syntax::{Snapshot, parse};

#[test]
fn edit_each_character_at_structural_boundaries() {
    let id = FileId(17);
    for source in [
        "Pre.\n\n@box { @strong { café } }\n\nBody.\n\n@box { @em { End } }\n",
        "One.\n  ```rust\n\n@foo\n  ```\n\n// notes\n| a | b |\n\nLast.",
        "One.\n@code(frame: on)\n  ~~~\n@foo { café\n  ~~~\nAfter.\nLast.",
        "@page(a4)\n\n@title { Hello }\n\n![x](p.png)\n\n@draw { @circle((32,32),5,fill: red) }\nAfter",
        "@section\n  { Intro }\r\n  Words.\r\n@pagebreak\r\nNext\nLast",
    ] {
        let old = Snapshot::new(id, source);
        assert!(old.tree().diagnostics.is_empty(), "{source}");
        for (i, c) in source.char_indices() {
            for replacement in ["", "é", "\n", "{", "}", "@", "\n```\n", "\n\nNext.\n\n"] {
                let mut text = source.to_string();
                text.replace_range(i..i + c.len_utf8(), replacement);
                let next = old.revise(text);
                assert_eq!(
                    next.tree().as_ref(),
                    &parse(id, next.source()),
                    "edit {i} {:?} in {source}",
                    replacement
                );
                let undo = next.revise(source.to_owned());
                assert_eq!(
                    undo.tree(),
                    old.tree(),
                    "undo {i} {:?} in {source}",
                    replacement
                );
            }
        }
    }
}

#[test]
fn middle_edits_scan_only_the_changed_lines() {
    let source = "Paragraph.\n\n".repeat(100);
    let mut rev = Snapshot::new(FileId(0), source);
    for change in ["café", "a", "@box { @em { added } }", ""] {
        let mut edited = rev.source().to_string();
        edited.insert_str(603, change);
        rev = rev.revise(edited);
        assert!(rev.scanned().len() < 64);
        assert_eq!(rev.tree().as_ref(), &parse(FileId(0), rev.source()));
    }
}

#[test]
fn scalar_change_can_join_a_command_to_its_body() {
    let source = "Intro.\n@box\n\u{200b}{ Body }\nAfter.\nLast.";
    let old = Snapshot::new(FileId(0), source);
    let new = old.revise(source.replace('\u{200b}', "\u{2002}"));
    assert_eq!(new.tree().as_ref(), &parse(FileId(0), new.source()));
}
