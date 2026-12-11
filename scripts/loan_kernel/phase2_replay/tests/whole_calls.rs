//! 从同一份 Phase 2 源码快照提取整值借用、交付和返回处的直接移动。
#[path = "baseline/compare.rs"]
mod compare;
#[path = "whole_calls/exclusive.rs"]
mod exclusive;
#[path = "whole_calls/fields.rs"]
mod fields;
#[path = "whole_calls/guarded.rs"]
mod guarded;
mod host;
#[path = "whole_calls/moves.rs"]
mod moves;
#[path = "whole_calls/named.rs"]
mod named;
mod whole_call_input;

use koven_offline_kernel::Failure;
use koven_offline_kernel::input::{Edge, Mode, Op, Span, TypeClass};
use koven_offline_kernel::ownership::{check_flow, unique_prior_move};
use whole_call_input::project;

const AFTER: &str = include_str!("../../differential_cases/move-after-shared-call.ko");
const DURING: &str = include_str!("../../differential_cases/move-during-shared-call.ko");

fn site(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn compare_call_diagnostics(source: &str, errors: &[whole_call_input::LocatedRejection]) {
    use compare::{Comparison, compare_diagnostics};
    let expected = errors.iter().map(|d| {
        let code = match d.rejection.code {
            "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE" => {
                assert_eq!(d.rejection.conflict, None);
                assert_eq!(d.origin, d.rejection.prior_move);
                "L0131"
            }
            "LOAN_IMMUTABLE" => "L0134",
            "LOAN_CONFLICT" => {
                assert_eq!(d.rejection.prior_move, None);
                assert!(d.rejection.conflict.is_some());
                "L0135"
            }
            code => panic!("unexpected call diagnostic {code}"),
        };
        (
            code,
            d.primary,
            d.origin.expect("diagnostic origin"),
            d.parameter,
        )
    });
    assert_eq!(
        compare_diagnostics(source, expected),
        Ok(Comparison::Match),
        "{source}"
    );
}

#[test]
fn frozen_call_moves_the_selected_argument_and_the_loan_ends_before_return() {
    let input = project(AFTER, "transfer").unwrap();
    assert_eq!(input.types, [TypeClass::PureMoveOnly]);
    assert_eq!(input.locals.len(), 2);
    let [block] = &input.blocks[..] else {
        panic!("expected a single source block")
    };
    assert!(matches!(block.edge, Edge::Return));
    let [first, second, call, returned] = &block.statements[..] else {
        panic!("incomplete handoff")
    };
    assert!(matches!(
        (&first.op, &second.op),
        (Op::Init(0), Op::Init(1))
    ));
    let Op::CallUnit {
        callee, arguments, ..
    } = &call.op
    else {
        panic!("expected a synchronous call")
    };
    let args: Vec<_> = arguments.iter().map(|a| (a.local, a.span)).collect();
    assert_eq!(args, [(0, site(199, 207)), (1, site(209, 218))]);
    let modes: Vec<_> = input.callees[*callee].iter().map(|p| p.mode).collect();
    assert_eq!(modes, [Mode::Shared, Mode::Own]);
    assert!(matches!(returned.op, Op::Move(0)));
    assert_eq!(returned.span, site(231, 239));
    assert_eq!(unique_prior_move(&input), Ok(None));
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn the_same_binding_in_both_arguments_conflicts_at_the_two_original_spans() {
    let input = project(DURING, "transfer").unwrap();
    assert_eq!(unique_prior_move(&input), Ok(None));
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: site(209, 217),
            conflict: Some(site(199, 207)),
        })
    );
}

#[test]
fn renaming_the_bindings_preserves_identity_and_returning_the_handed_off_one_is_rejected() {
    let renamed = AFTER
        .replace("Resource", "Packet")
        .replace("original", "source")
        .replace("unrelated", "destination")
        .replace("inspect", "observe")
        .replace("transfer", "forward");
    assert_eq!(check_flow(project(&renamed, "forward").unwrap()), Ok(()));
    for (function, source, name) in [
        (
            "transfer",
            AFTER.replace("return original", "return unrelated"),
            "unrelated",
        ),
        (
            "forward",
            renamed.replace("return source", "return destination"),
            "destination",
        ),
    ] {
        let start = source.rfind(name).unwrap();
        let argument = source.find(&format!(", {name})")).unwrap() + ", ".len();
        let input = project(&source, function).unwrap();
        assert_eq!(
            unique_prior_move(&input),
            Ok(Some(site(argument, argument + name.len())))
        );
        assert_eq!(
            check_flow(input),
            Err(Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: site(start, start + name.len()),
                conflict: None,
            })
        );
    }
}

#[test]
fn swapping_both_argument_bindings_can_leave_the_second_local_available_for_return() {
    let source = AFTER
        .replace(
            "inspect(original, unrelated)",
            "inspect(unrelated, original)",
        )
        .replace("return original", "return unrelated");
    let input = project(&source, "transfer").unwrap();
    assert_eq!(check_flow(input), Ok(()));
    let wrong = source.replace("return unrelated", "return original");
    let start = wrong.rfind("original").unwrap();
    assert_eq!(
        check_flow(project(&wrong, "transfer").unwrap()),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: site(start, start + "original".len()),
            conflict: None,
        })
    );
}

#[test]
fn structurally_identical_classes_keep_their_nominal_local_and_formal_types() {
    let source = format!("class Packet(val id: Int)\n{AFTER}")
        .replace("own second: Resource", "own second: Packet")
        .replace("unrelated = Resource(2)", "unrelated = Packet(2)");
    let input = project(&source, "transfer").unwrap();
    let first = input.locals[0].ty;
    let second = input.locals[1].ty;
    assert_ne!(first, second);
    assert_eq!(input.types[first], TypeClass::PureMoveOnly);
    assert_eq!(input.types[second], TypeClass::PureMoveOnly);
    assert_eq!(input.callees[0][0].ty, first);
    assert_eq!(input.callees[0][1].ty, second);
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn unsupported_caller_effects_cannot_disappear_from_a_successful_projection() {
    for source in [
        AFTER.replace(
            "    return original",
            "    inspect(original, unrelated)\n    return original",
        ),
        AFTER.replace("return original", "return Resource(3)"),
        AFTER.replace("Resource(1)", "Resource(read())") + "\nfun read(): Int = 1\n",
    ] {
        assert!(project(&source, "transfer").is_err(), "{source}");
    }
}

#[test]
fn only_the_selected_overload_can_contribute_effects_to_the_call() {
    let overload =
        "\nfun inspect(borrow first: Int, own second: Resource): Unit { println(\"unused\") }\n";
    let source = format!("{AFTER}{overload}");
    assert_eq!(check_flow(project(&source, "transfer").unwrap()), Ok(()));
    let selected_effect = source.replace(
        "Resource): Unit {}",
        "Resource): Unit { println(\"taken\") }",
    );
    assert!(project(&selected_effect, "transfer").is_err());
}
