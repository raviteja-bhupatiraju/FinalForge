//! Code action groups and the language support matrix (`actions`, `matrix`).

use super::actions::{self, Group};
use super::matrix::{self, Lang, Op, Support};
use lsp_types as lt;
use std::path::Path;
fn ca(title: &str, kind: &str) -> lt::CodeActionOrCommand {
    lt::CodeActionOrCommand::CodeAction(lt::CodeAction {
        title: title.into(),
        kind: Some(lt::CodeActionKind::from(kind.to_string())),
        ..Default::default()
    })
}

#[test]
fn code_actions_are_sorted_into_groups() {
    let list = vec![
        ca("Add missing match arms", "quickfix"),
        ca("Inline variable", "refactor.inline"),
        ca("Extract into function", "refactor.extract"),
        ca("Extract into variable", "refactor.extract"),
        ca("Generate `new` method", ""),
        ca("Replace if let with match", "refactor.rewrite"),
        ca("Organize imports", "source.organizeImports"),
        ca("Extract module", "refactor.extract"),
    ];
    let m = actions::menu_entries(&list, false);
    let titles: Vec<_> = m.iter().map(|e| (e.group, e.title.as_str())).collect();
    assert_eq!(titles[0].0, Group::Extract);
    assert!(
        !m.iter().any(|e| e.group == Group::QuickFix),
        "quick fixes stay out unless asked"
    );
    assert_eq!(
        m.iter().find(|e| e.title == "Extract module").unwrap().op,
        Some(Op::MoveToModule)
    );
    assert_eq!(actions::find_op(&list, Op::ExtractFunction), Some(2));
    assert_eq!(actions::find_op(&list, Op::ExtractVariable), Some(3));
    assert_eq!(actions::find_op(&list, Op::InlineVariable), Some(1));
    assert_eq!(actions::find_op(&list, Op::OrganizeImports), Some(6));
    assert_eq!(actions::find_op(&list, Op::Generate), Some(4));
    assert_eq!(actions::find_op(&list, Op::ConvertForm), Some(5));
    assert_eq!(actions::find_op(&list, Op::ChangeSignature), None);
    assert_eq!(actions::menu_entries(&list, true).len(), 8);
}

#[test]
fn disabled_actions_stay_but_are_marked_and_never_picked() {
    let mut a = lt::CodeAction {
        title: "Extract into function".into(),
        kind: Some(lt::CodeActionKind::REFACTOR_EXTRACT),
        ..Default::default()
    };
    a.disabled = Some(lt::CodeActionDisabled {
        reason: "no expression".into(),
    });
    let list = vec![lt::CodeActionOrCommand::CodeAction(a)];
    let m = actions::menu_entries(&list, false);
    assert_eq!(m.len(), 1);
    assert!(m[0].label().contains("not here: no expression"));
    assert_eq!(actions::find_op(&list, Op::ExtractFunction), None);
}

#[test]
fn the_matrix_has_a_cell_for_every_pair_and_says_why_not() {
    for l in matrix::LANGS {
        for o in matrix::OPS {
            let _ = matrix::support(o, l);
        }
    }
    assert!(matches!(
        matrix::support(Op::ExtractFunction, Lang::Zig),
        Support::No(_)
    ));
    assert_eq!(
        matrix::not_available(Op::ExtractFunction, Lang::Zig),
        "Extract function / method is not available for Zig (zls: zls offers no such code action)."
    );
    assert!(matrix::support(Op::OrganizeImports, Lang::Rust).available());
    assert!(matrix::support(Op::SafeDelete, Lang::Nim).available());
    assert_eq!(Lang::of_path(Path::new("a/b.NIM")), Some(Lang::Nim));
    assert_eq!(Lang::of_path(Path::new("x.txt")), None);
    let t = matrix::matrix_text();
    assert!(t.contains("Organize imports") && t.lines().count() > 15);
    assert!(matrix::lang_text(Lang::Rust).contains("rust-analyzer"));
}
