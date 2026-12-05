//! 从拥有源码的 Phase 2 快照重放字段值用途；旧所有权结果仅作为外部对照。
mod baseline;
mod field_cases;
mod field_input;
mod host;
#[path = "host/output.rs"]
mod output_host;
#[path = "../../rust/tests/support/python_replay.rs"]
mod python_replay;

use field_input::from_source;
use koven_offline_kernel::field_values::{Outcome, check};
use koven_offline_kernel::input::Span;

const COPY: &str = include_str!("../../differential_cases/field-move-copyable-read.ko");
const WHOLE: &str = include_str!("../../differential_cases/field-move-whole-consume.ko");
const AFTER_MOVE: &str = include_str!("../../differential_cases/field-move-read-after-consume.ko");
const PARTIAL: &str = include_str!(
    "../../../../crates/lang-frontend/tests/fixtures/phase3/structural-fail/partial-move.ko"
);

fn replay(source: &str, function: &str) -> Outcome {
    let input = from_source(source, function).expect("样例应交付完整的直线调用输入");
    check(&input).expect("宿主交付的根、类型、声明和源码区间应通过结构检查")
}

fn site(start: usize, end: usize) -> Span {
    Span { start, end }
}

#[test]
fn repeated_field_copies_and_whole_value_handoff_preserve_the_selected_owner() {
    assert_eq!(replay(COPY, "read"), Outcome::Retained);
    assert_eq!(replay(WHOLE, "consume"), Outcome::Transferred);
    let input = from_source(COPY, "read").unwrap();
    assert_eq!(input.uses.len(), 2);
    assert!(input.uses[0].field.is_some());
    assert_eq!(input.uses[0].field, input.uses[1].field);
    assert_eq!(input.uses[0].parameter, input.uses[1].parameter);
}

#[test]
fn partial_move_preserves_field_declaration_and_selected_parameter() {
    assert_eq!(
        replay(PARTIAL, "fail"),
        Outcome::Rejected {
            code: "L0132",
            primary: site(182, 187),
            origin: site(45, 50),
            parameter: site(79, 97),
        }
    );
}

#[test]
fn field_read_after_handoff_preserves_the_earlier_move_and_current_parameter() {
    assert_eq!(
        replay(AFTER_MOVE, "fail"),
        Outcome::Rejected {
            code: "L0131",
            primary: site(234, 240),
            origin: site(212, 216),
            parameter: site(130, 144),
        }
    );
}

#[test]
fn swapping_type_arguments_changes_whether_the_same_field_is_copied() {
    let source = PARTIAL
        .replace("Pair<Resource, Int>", "Pair<Int, Resource>")
        .replace("own item: Resource", "own item: Int");
    assert_eq!(replay(&source, "fail"), Outcome::Retained);
}

#[test]
fn overloads_with_the_same_spelling_keep_the_selected_parameters_separate() {
    let source = AFTER_MOVE.replace("number(", "take(");
    let input = from_source(&source, "fail").unwrap();
    assert_ne!(input.uses[0].parameter, input.uses[1].parameter);
    let second = source.find("own value: Int").unwrap();
    let prior_move = source.find("take(pair)").unwrap() + "take(".len();
    assert_eq!(
        check(&input).unwrap(),
        Outcome::Rejected {
            code: "L0131",
            primary: site(230, 236),
            origin: site(prior_move, prior_move + 4),
            parameter: site(second, second + "own value: Int".len()),
        }
    );
}

#[test]
fn field_renaming_and_a_multibyte_comment_move_anchors_with_the_source() {
    let source = PARTIAL
        .replace("first", "payload")
        .replace("take(pair.payload)", "/*甲*/ take(pair.payload)");
    let declaration = source.find("payload: A").unwrap();
    let access = source.rfind("payload").unwrap();
    let parameter = source.find("own item: Resource").unwrap();
    assert_eq!(
        replay(&source, "fail"),
        Outcome::Rejected {
            code: "L0132",
            primary: site(access, access + "payload".len()),
            origin: site(declaration, declaration + "payload".len()),
            parameter: site(parameter, parameter + "own item: Resource".len()),
        }
    );
}

#[test]
fn a_generic_callee_carries_its_instantiated_parameter_type_at_each_use() {
    let source = COPY
        .replace("fun take(own number: Int)", "fun <T> take(own number: T)")
        .replace("    take(pair.second)\n}", "    take(pair)\n}");
    let input = from_source(&source, "read").unwrap();
    let [copy, handoff] = input.uses.as_slice() else {
        panic!("expected two argument uses")
    };
    assert_ne!(copy.parameter, handoff.parameter);
    assert_eq!(
        input.parameters[copy.parameter].span,
        input.parameters[handoff.parameter].span
    );
    assert_ne!(
        input.parameters[copy.parameter].ty,
        input.parameters[handoff.parameter].ty
    );
    assert_eq!(check(&input).unwrap(), Outcome::Transferred);
}

#[test]
fn selecting_one_body_excludes_operations_from_a_rejected_sibling() {
    let source = format!(
        "{AFTER_MOVE}\nfun keep(own pair: Pair<Resource, Int>): Unit {{ number(pair.second) }}"
    );
    assert_eq!(replay(&source, "keep"), Outcome::Retained);
    assert_eq!(replay(&source, "fail"), replay(AFTER_MOVE, "fail"));
}

#[test]
fn a_branch_or_an_unresolved_call_cannot_supply_a_partial_straight_line_input() {
    let branched = WHOLE.replace("take(pair)", "if (true) { take(pair) }");
    let unresolved = WHOLE.replace("take(pair)", "absent(pair)");
    assert!(from_source(&branched, "consume").is_err());
    assert!(from_source(&unresolved, "consume").is_err());
    let extra = WHOLE.replace("take(pair)", "take(pair)\n    val ignored = 4");
    assert!(from_source(&extra, "consume").is_err());
}
