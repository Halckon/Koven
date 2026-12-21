//! 手工关联同一份 .ko 的声明和每个正常返回，不读取 Python 或 v1 的来源判定。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{Mode, Span, TypeClass};
use lang_frontend_kernel::return_origin::{
    Field, FieldReturn, Formal, Forward, Input, Signature, check,
};

const LAST_USE: &str = include_str!("../../differential_cases/wrapper-origin-last-use.ko");
const LIVE_SOURCE: &str = include_str!("../../differential_cases/wrapper-origin-live-source.ko");
const WRONG_LEAF: &str = include_str!("../../differential_cases/wrapper-origin-wrong-leaf.ko");
const WRONG_BRANCH: &str = include_str!("../../differential_cases/wrapper-origin-wrong-branch.ko");

// 每个锚点在前缀限定后必须唯一。仅用于把已给出的身份定位到原始源码字节。
fn anchor(source: &str, prefix: &str, text: &str) -> Span {
    let needle = format!("{prefix}{text}");
    let mut matches = source.match_indices(&needle);
    let start = matches.next().unwrap().0 + prefix.len();
    assert!(matches.next().is_none());
    Span {
        start,
        end: start + text.len(),
    }
}

fn fixture(source: &str, returned_root: usize, calls: &[(&str, [usize; 2])]) -> Input {
    let formal = |name| Formal {
        ty: 0,
        mode: Mode::Shared,
        span: anchor(source, "borrow ", name),
    };
    let body = if returned_root == 1 {
        "selected.name"
    } else {
        "spare.name"
    };
    Input {
        source_len: source.len(),
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        fields: vec![Field {
            owner: 0,
            ty: 1,
            span: anchor(source, "val ", "name"),
            stable: true,
        }],
        leaf: Signature {
            parameters: [formal("spare"), formal("selected")],
            from: 1,
            result: 1,
        },
        returned: FieldReturn {
            root: returned_root,
            field: 0,
            span: anchor(source, "= ", body),
        },
        wrapper: Signature {
            parameters: [formal("source"), formal("second")],
            from: 0,
            result: 1,
        },
        exits: calls
            .iter()
            .map(|(expression, arguments)| Forward {
                arguments: *arguments,
                span: anchor(source, "", expression),
            })
            .collect(),
    }
}

#[test]
fn both_caller_bodies_share_the_same_valid_callee_proof() {
    for source in [LAST_USE, LIVE_SOURCE] {
        let input = fixture(source, 1, &[("leaf(second, source)", [1, 0])]);
        let proof = check(&input).unwrap();
        assert_eq!((proof.source_parameter(), proof.field()), (0, 0));
        assert!(std::ptr::eq(proof.signature(), &input.wrapper));
    }
}

#[test]
fn the_wrong_leaf_reports_the_actual_field_expression_and_leaf_declaration() {
    let input = fixture(WRONG_LEAF, 0, &[("leaf(second, source)", [1, 0])]);
    assert_eq!(
        check(&input).err(),
        Some(Failure::Reject {
            code: "L0162",
            local: 0,
            span: Span {
                start: 119,
                end: 129
            },
            conflict: Some(Span { start: 70, end: 78 }),
        })
    );
}

#[test]
fn each_wrapper_exit_remaps_the_leafs_result_parameter_independently() {
    let input = fixture(
        WRONG_BRANCH,
        1,
        &[
            ("leaf(second, source)", [1, 0]),
            ("leaf(source, second)", [0, 1]),
        ],
    );
    assert_eq!(
        check(&input).err(),
        Some(Failure::Reject {
            code: "L0162",
            local: 1,
            span: Span {
                start: 291,
                end: 311
            },
            conflict: Some(Span {
                start: 151,
                end: 157
            }),
        })
    );
}

#[test]
fn the_same_slot_in_two_inputs_keeps_each_proofs_own_declaration() {
    let left = fixture(LAST_USE, 1, &[("leaf(second, source)", [1, 0])]);
    let mut right = fixture(LIVE_SOURCE, 1, &[("leaf(second, source)", [1, 0])]);
    right.fields[0].span = Span { start: 0, end: 1 };
    let l = check(&left).unwrap();
    let r = check(&right).unwrap();
    assert_eq!(l.field(), r.field());
    assert!(std::ptr::eq(l.field_declaration(), &left.fields[0]));
    assert!(std::ptr::eq(r.field_declaration(), &right.fields[0]));
    assert_ne!(l.field_declaration().span, r.field_declaration().span);
}

mod caller_evidence {
    use super::*;
    use lang_frontend_kernel::input::Argument;
    use lang_frontend_kernel::return_origin::caller::{self, Event, Outcome, ValueParameter};

    fn binding(source: &str, second: &str, second_local: usize) -> caller::Input {
        let call_text = format!("nameOf(source, {second})");
        caller::Input {
            owners: vec![0, 0],
            parameters: vec![ValueParameter {
                ty: 0,
                mode: Mode::Own,
                span: anchor(source, "fun consume(", "own h: Holder"),
            }],
            initializer: anchor(source, "", &format!("borrow val view = {call_text}")),
            call: anchor(source, "", &call_text),
            arguments: [
                Argument {
                    local: 0,
                    span: anchor(source, "nameOf(", "source"),
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
                Argument {
                    local: second_local,
                    span: anchor(source, "nameOf(source, ", second),
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
            ],
            events: Vec::new(),
        }
    }

    fn consume(source: &str, name: &str, local: usize) -> Event {
        Event::Consume {
            argument: Argument {
                local,
                span: anchor(source, "consume(", name),
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
            parameter: 0,
            statement: anchor(source, "", &format!("consume({name})")),
        }
    }

    fn last_use(source: &str) -> [Event; 2] {
        let statement = anchor(source, "", "println(view)");
        [
            Event::Use {
                operand: anchor(source, "println(", "view"),
                statement,
            },
            Event::End { at: statement.end },
        ]
    }

    #[test]
    fn an_unrelated_move_then_the_final_view_use_releases_the_source() {
        let cfg = fixture(LAST_USE, 1, &[("leaf(second, source)", [1, 0])]);
        let proof = check(&cfg).unwrap();
        let mut caller = binding(LAST_USE, "other", 1);
        caller.events.push(consume(LAST_USE, "other", 1));
        caller.events.extend(last_use(LAST_USE));
        caller.events.push(consume(LAST_USE, "source", 0));
        assert_eq!(
            caller::check(&proof, &caller),
            Ok(Outcome::Accepted {
                source: 0,
                field: 0,
                end: 460
            })
        );
    }

    #[test]
    fn consuming_the_live_source_reports_the_call_argument_and_own_parameter() {
        let cfg = fixture(LIVE_SOURCE, 1, &[("leaf(second, source)", [1, 0])]);
        let mut caller = binding(LIVE_SOURCE, "other", 1);
        caller.events.push(consume(LIVE_SOURCE, "source", 0));
        caller.events.extend(last_use(LIVE_SOURCE));
        let result = caller::check(&check(&cfg).unwrap(), &caller);
        assert_eq!(
            result,
            Ok(Outcome::Rejected {
                code: "L0135",
                local: 0,
                primary: Span {
                    start: 436,
                    end: 442
                },
                origin: Span {
                    start: 409,
                    end: 415
                },
                parameter: Span { start: 43, end: 56 },
            })
        );
    }

    #[test]
    fn repeated_actuals_preserve_the_proved_second_argument_anchor() {
        let source = LIVE_SOURCE
            .replace(
                "nameOf(borrow source: Holder, borrow second: Holder)",
                "nameOf(borrow second: Holder, borrow source: Holder)",
            )
            .replace("nameOf(source, other)", "nameOf(source, source)");
        let mut cfg = fixture(&source, 1, &[("leaf(second, source)", [0, 1])]);
        cfg.wrapper.parameters.swap(0, 1);
        cfg.wrapper.from = 1;
        let mut caller = binding(&source, "source", 0);
        caller.events.push(consume(&source, "source", 0));
        caller.events.extend(last_use(&source));
        assert_eq!(
            caller::check(&check(&cfg).unwrap(), &caller),
            Ok(Outcome::Rejected {
                code: "L0135",
                local: 0,
                primary: Span {
                    start: 437,
                    end: 443
                },
                origin: Span {
                    start: 417,
                    end: 423
                },
                parameter: Span { start: 43, end: 56 },
            })
        );
    }

    #[test]
    fn repeated_shared_uses_in_one_call_end_together() {
        let source = LAST_USE.replace("println(view)", "see(view, view)")
            + "\nfun see(borrow a: String, borrow b: String): Unit {}\n";
        let cfg = fixture(&source, 1, &[("leaf(second, source)", [1, 0])]);
        let mut caller = binding(&source, "other", 1);
        let statement = anchor(&source, "", "see(view, view)");
        caller.events = vec![
            consume(&source, "other", 1),
            Event::Use {
                operand: anchor(&source, "see(", "view"),
                statement,
            },
            Event::Use {
                operand: anchor(&source, "see(view, ", "view"),
                statement,
            },
            Event::End { at: statement.end },
            consume(&source, "source", 0),
        ];
        assert_eq!(
            caller::check(&check(&cfg).unwrap(), &caller),
            Ok(Outcome::Accepted {
                source: 0,
                field: 0,
                end: statement.end
            })
        );
    }

    #[test]
    fn a_second_handoff_after_end_reports_the_first_move() {
        let source = LAST_USE.replace(
            "    consume(source)\n",
            "    consume(source)\n    consume(source)\n",
        );
        let cfg = fixture(&source, 1, &[("leaf(second, source)", [1, 0])]);
        let mut caller = binding(&source, "other", 1);
        caller.events.push(consume(&source, "other", 1));
        caller.events.extend(last_use(&source));
        for (start, call) in source.match_indices("consume(source)") {
            let operand = start + "consume(".len();
            caller.events.push(Event::Consume {
                argument: Argument {
                    local: 0,
                    span: Span {
                        start: operand,
                        end: operand + "source".len(),
                    },
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
                parameter: 0,
                statement: Span {
                    start,
                    end: start + call.len(),
                },
            });
        }
        assert_eq!(
            caller::check(&check(&cfg).unwrap(), &caller),
            Ok(Outcome::Rejected {
                code: "L0131",
                local: 0,
                primary: Span {
                    start: 493,
                    end: 499
                },
                origin: Span {
                    start: 473,
                    end: 479
                },
                parameter: Span { start: 43, end: 56 },
            })
        );
    }

    #[test]
    fn an_unused_result_ends_at_the_initializing_statement() {
        let source = LAST_USE.replace("    println(view)\n", "");
        let cfg = fixture(&source, 1, &[("leaf(second, source)", [1, 0])]);
        let mut caller = binding(&source, "other", 1);
        let end = caller.initializer.end;
        caller.events = vec![
            Event::End { at: end },
            consume(&source, "other", 1),
            consume(&source, "source", 0),
        ];
        assert_eq!(
            caller::check(&check(&cfg).unwrap(), &caller),
            Ok(Outcome::Accepted {
                source: 0,
                field: 0,
                end
            })
        );
    }
}
