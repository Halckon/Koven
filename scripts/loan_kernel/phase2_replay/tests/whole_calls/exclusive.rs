//! 整根独占借用保留完整操作数，前端按失败阶段分别定位到 & 或根名。
use crate::whole_call_input::{LocatedRejection, project_without_prints};
use koven_offline_kernel::input::{Mode, Op, Span};

const DISTINCT: &str = include_str!("../../../differential_cases/exclusive-call-distinct-owner.ko");
const IMMUTABLE: &str =
    include_str!("../../../differential_cases/exclusive-call-immutable-owner.ko");
const OVERLAP: &str =
    include_str!("../../../differential_cases/exclusive-call-overlapping-owner.ko");

fn at(text: &str, prefix: &str, token: &str) -> Span {
    let start = text.find(&format!("{prefix}{token}")).unwrap() + prefix.len();
    super::site(start, start + token.len())
}

fn checked<const N: usize>(text: &str) -> [LocatedRejection; N] {
    let projection = project_without_prints(text, "transfer").unwrap();
    let errors = projection.diagnostics().unwrap();
    crate::compare_call_diagnostics(text, &errors);
    errors.try_into().unwrap()
}

#[test]
fn frozen_calls_distinguish_a_readonly_declaration_from_an_active_exclusive_loan() {
    let projection = project_without_prints(DISTINCT, "transfer").unwrap();
    assert!(projection.input.locals[0].mutable);
    assert!(!projection.input.locals[1].mutable);
    let Op::CallUnit { callee, arguments } = &projection.input.blocks[0].statements[2].op else {
        panic!("expected a whole-root call")
    };
    let params = &projection.input.callees[*callee];
    assert_eq!(
        (params[0].mode, params[1].mode),
        (Mode::Inout, Mode::Shared)
    );
    assert_eq!((arguments[0].local, arguments[1].local), (0, 1));
    assert_eq!(arguments[0].span, at(DISTINCT, "inspect(", "&original"));
    let errors = projection.diagnostics().unwrap();
    assert!(errors.is_empty());
    crate::compare_call_diagnostics(DISTINCT, &errors);

    let [denied] = checked(IMMUTABLE);
    assert_eq!(denied.rejection.code, "LOAN_IMMUTABLE");
    assert_eq!(denied.primary, at(IMMUTABLE, "inspect(", "&"));
    assert_eq!(denied.origin, Some(at(IMMUTABLE, "val ", "original")));
    assert_eq!(
        denied.parameter,
        Some(at(IMMUTABLE, "", "inout first: Resource"))
    );

    let [conflict] = checked(OVERLAP);
    assert_eq!(conflict.rejection.code, "LOAN_CONFLICT");
    assert_eq!(conflict.primary, at(OVERLAP, ", ", "original"));
    assert_eq!(
        conflict.rejection.conflict,
        Some(at(OVERLAP, "inspect(", "&original"))
    );
    assert_eq!(conflict.origin, Some(at(OVERLAP, "inspect(", "&")));
    assert_eq!(
        conflict.parameter,
        Some(at(OVERLAP, "", "borrow second: Resource"))
    );
}

#[test]
fn a_named_write_after_a_read_points_to_the_marker_and_the_selected_formal() {
    let text = OVERLAP.replace(
        "&original, original",
        "second = original, first = & /* 写入 */ original",
    );
    let [error] = checked(&text);
    assert_eq!(error.rejection.code, "LOAN_CONFLICT");
    assert_eq!(
        error.rejection.span,
        at(&text, "first = ", "& /* 写入 */ original")
    );
    assert_eq!(error.primary, at(&text, "first = ", "&"));
    assert_eq!(error.origin, Some(at(&text, "second = ", "original")));
    assert_eq!(
        error.parameter,
        Some(at(&text, "", "inout first: Resource"))
    );

    // 同根已有共享借用，但不可变绑定在尝试建立独占借用前就被拒绝。
    let readonly = text.replace("var original", "val original");
    let [denied] = checked(&readonly);
    assert_eq!(denied.rejection.code, "LOAN_IMMUTABLE");
    assert_eq!(denied.origin, Some(at(&readonly, "val ", "original")));
}

#[test]
fn only_a_successful_handoff_prevents_returning_the_root() {
    let text = OVERLAP.replace("borrow second", "own second");
    let [blocked] = checked(&text);
    assert_eq!(blocked.rejection.code, "LOAN_CONFLICT");
    assert_eq!(blocked.origin, Some(at(&text, "inspect(", "&")));

    // 被拒绝的独占借用不阻止随后的交付，返回必须指回该次交付。
    let readonly = text.replace("var original", "val original");
    let [write, returned] = checked(&readonly);
    assert_eq!(write.rejection.code, "LOAN_IMMUTABLE");
    assert_eq!(returned.rejection.code, "MOVE_UNAVAILABLE");
    assert_eq!(returned.origin, Some(at(&readonly, ", ", "original")));
    assert_eq!(returned.parameter, None);
}

#[test]
fn a_moved_root_fails_at_its_name_before_mutability_is_checked() {
    let source = OVERLAP.replace("borrow second", "own second").replace(
        "&original, original",
        "second = original, first = & /* 已交付 */ original",
    );
    for text in [
        source.clone(),
        source.replace("var original", "val original"),
    ] {
        let [write, returned] = checked(&text);
        let moved = at(&text, "second = ", "original");
        assert_eq!(write.rejection.code, "LOAN_UNAVAILABLE");
        assert_eq!(write.primary, at(&text, "/* 已交付 */ ", "original"));
        assert_eq!(
            write.parameter,
            Some(at(&text, "", "inout first: Resource"))
        );
        assert_eq!(returned.rejection.code, "MOVE_UNAVAILABLE");
        assert_eq!(returned.primary, at(&text, "return ", "original"));
        for error in [write, returned] {
            assert_eq!(error.rejection.prior_move, Some(moved));
            assert_eq!(error.origin, Some(moved));
        }
    }
}

#[test]
fn two_exclusive_arguments_keep_both_markers_and_selected_declarations() {
    let text = DISTINCT
        .replace("borrow second", "inout second")
        .replace("val unrelated", "var unrelated")
        .replace(
            "&original, unrelated",
            "second = &unrelated, first = & /* 后 */ original",
        );
    let [] = checked(&text);
    let same = text.replace("&unrelated", "&original");
    let [conflict] = checked(&same);
    assert_eq!(conflict.primary, at(&same, "first = ", "&"));
    assert_eq!(conflict.origin, Some(at(&same, "second = ", "&")));
    assert_eq!(
        conflict.parameter,
        Some(at(&same, "", "inout first: Resource"))
    );

    let immutable = text.replace("var ", "val ");
    let [second, first] = checked(&immutable);
    for (error, name) in [(second, "unrelated"), (first, "original")] {
        assert_eq!(error.rejection.code, "LOAN_IMMUTABLE");
        assert_eq!(error.origin, Some(at(&immutable, "val ", name)));
    }
}

#[test]
fn the_exclusive_projection_does_not_admit_other_valid_source_shapes() {
    for text in [
        super::AFTER.replace("val original", "var original"),
        DISTINCT.replace("Unit {}", "Unit { val extra = Resource(3) }"),
        DISTINCT.replace(
            "class Resource(val id: Int)",
            "class Resource(val id: Int) { deinit() {} }",
        ),
        DISTINCT.replace(
            "    return original",
            "    inspect(&original, unrelated)\n    return original",
        ),
        DISTINCT
            .replace("borrow second: Resource", "borrow second: Int")
            .replace(", unrelated)", ", unrelated.id)"),
        DISTINCT.replace(
            "    inspect(&original, unrelated)",
            "    val saved = unrelated\n    inspect(&original, saved)",
        ),
        DISTINCT.replace(
            "    return original",
            "    original = Resource(3)\n    return original",
        ),
        // 主干只投影首个实参上的字段借用；字段在前、独占在后仍不能进入独占调用。
        DISTINCT
            .replace(
                "inout first: Resource, borrow second: Resource",
                "borrow first: Int, inout second: Resource",
            )
            .replace("val unrelated", "var unrelated")
            .replace(
                "inspect(&original, unrelated)",
                "inspect(original.id, &unrelated)",
            ),
    ] {
        super::host::with_source(&text, |_, _, _| Ok(())).unwrap();
        assert!(project_without_prints(&text, "transfer").is_err(), "{text}");
    }
}
