#[path = "fields/prints.rs"]
mod prints;
use super::whole_call_input::{check_with_field_location, project_with_parameters};
use super::{AFTER, site};
use koven_offline_kernel::Failure;
use koven_offline_kernel::input::{Mode, Op, Span, TypeClass};
use koven_offline_kernel::ownership::{check_flow, unique_prior_move};

const AFTER_FIELD: &str =
    include_str!("../../../differential_cases/move-after-field-borrow-call.ko");
const DURING_FIELD: &str =
    include_str!("../../../differential_cases/move-during-field-borrow-call.ko");

#[test]
fn saving_a_root_before_the_call_preserves_the_move_and_member_locations() {
    let base = AFTER_FIELD.replace("    inspect(", "    val saved = original\n    inspect(");
    for (returned, expected) in [("saved", Some(site(198, 206))), ("original", None)] {
        let source = base.replace("return original", &format!("return {returned}"));
        let (input, formals) = project_with_parameters(&source, "transfer").unwrap();
        assert_eq!(formals, [site(41, 58), site(60, 80)]);
        let transfer = &input.blocks[0].statements[2];
        assert!(matches!(transfer.op, Op::Transfer { from: 0, to: 2 }));
        assert_eq!(transfer.span, site(198, 206));
        assert_eq!(unique_prior_move(&input), Ok(expected));
        assert_eq!(
            check_with_field_location(&source, "transfer").unwrap(),
            (
                Err(Failure::Reject {
                    code: "LOAN_UNAVAILABLE",
                    local: 0,
                    span: site(219, 230),
                    conflict: None,
                }),
                Some(site(228, 230))
            )
        );
    }
}

#[test]
fn a_saved_root_can_be_borrowed_consumed_or_returned_using_its_resolved_type() {
    for template in [AFTER_FIELD, AFTER] {
        let source = template
            .replace(
                "    inspect(original",
                "    val saved = original\n    inspect(saved",
            )
            .replace("return original", "return saved");
        let (input, _) = project_with_parameters(&source, "transfer").unwrap();
        assert_eq!(check_flow(input), Ok(()), "{source}");
    }
    let source = AFTER_FIELD.replace(
        "    inspect(original.id, unrelated)",
        "    val saved = unrelated\n    inspect(original.id, saved)",
    );
    let (input, _) = project_with_parameters(&source, "transfer").unwrap();
    assert!(matches!(
        input.blocks[0].statements[2].op,
        Op::Transfer { from: 1, to: 2 }
    ));
    assert_eq!(check_flow(input), Ok(()));

    // 两个类都有 id。移交第二根后，字段和名义类型仍来自第二个声明。
    let source = format!("// 来源 🍂\nclass Packet(val id: Int)\n{source}")
        .replace("unrelated = Resource", "unrelated = Packet")
        .replace("transfer(): Resource", "transfer(): Packet")
        .replace("inspect(original.id, saved)", "inspect(saved.id, original)")
        .replace("return original", "return saved");
    let (input, _) = project_with_parameters(&source, "transfer").unwrap();
    assert_eq!(input.locals[2].ty, input.locals[1].ty);
    assert_ne!(input.locals[2].ty, input.locals[0].ty);
    let Op::CallSharedFieldOwn { field, .. } = &input.blocks[0].statements[3].op else {
        panic!("expected a field of the transferred root");
    };
    let id = source.find("id: Int").unwrap();
    assert_eq!(field.span, site(id, id + 2));
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn the_extra_binding_must_be_a_direct_immutable_transfer() {
    for declaration in [
        "var saved = original",
        "val saved = Resource(3)",
        "val saved = original\n    val again = saved",
    ] {
        let source =
            AFTER_FIELD.replace("    inspect(", &format!("    {declaration}\n    inspect("));
        super::host::with_source(&source, |_, _, _| Ok(())).unwrap();
        assert!(
            project_with_parameters(&source, "transfer").is_err(),
            "{source}"
        );
    }
}

#[test]
fn the_field_keeps_its_declared_type_and_full_source_place() {
    let (input, formals) = project_with_parameters(AFTER_FIELD, "transfer").unwrap();
    assert_eq!(formals, [site(41, 58), site(60, 80)]);
    let Op::CallSharedFieldOwn {
        callee,
        arguments: [shared, owned],
        field,
    } = &input.blocks[0].statements[2].op
    else {
        panic!("the source borrows a field")
    };
    let signature = &input.callees[*callee];
    assert_eq!(
        (field.owner, field.span),
        (input.locals[shared.local].ty, site(19, 21))
    );
    assert_ne!(field.ty, field.owner);
    assert_eq!(input.types[field.ty], TypeClass::Copyable);
    assert_eq!(
        (signature[0].ty, signature[0].mode),
        (field.ty, Mode::Shared)
    );
    assert_eq!(
        (signature[1].ty, signature[1].mode),
        (input.locals[owned.local].ty, Mode::Own)
    );
    assert_eq!((shared.local, shared.span), (0, site(194, 205)));
    assert_eq!((owned.local, owned.span), (1, site(207, 216)));
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn identical_roots_report_the_whole_argument_the_borrowed_place_and_the_owned_formal() {
    let (input, formals) = project_with_parameters(DURING_FIELD, "transfer").unwrap();
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: site(207, 215),
            conflict: Some(site(194, 205)),
        })
    );
    assert_eq!(
        &DURING_FIELD[formals[1].start..formals[1].end],
        "own second: Resource"
    );
    assert_eq!(formals[1], site(60, 80));
}

#[test]
fn the_selected_field_and_formal_follow_symbol_identity_past_an_unselected_overload() {
    let source = format!(
        "class Packet(val id: Int)\nfun inspect(borrow first: String, own second: Packet): Unit {{}}\n{}",
        AFTER_FIELD
            .replace(
                "class Resource(val id: Int)",
                "class Resource(val number: Int)"
            )
            .replace("own second: Resource", "own second: Packet")
            .replace("unrelated = Resource(2)", "unrelated = Packet(2)")
            .replace("original.id", "original.number")
    );
    let (input, params) = project_with_parameters(&source, "transfer").unwrap();
    let Op::CallSharedFieldOwn {
        field,
        arguments: [a, b],
        ..
    } = &input.blocks[0].statements[2].op
    else {
        panic!("missing field")
    };
    assert_eq!(&source[field.span.start..field.span.end], "number");
    assert_eq!(&source[a.span.start..a.span.end], "original.number");
    assert_eq!(field.owner, input.locals[a.local].ty);
    assert_ne!(field.owner, input.locals[b.local].ty);
    assert_eq!(params[1].start, source.rfind("own second: Packet").unwrap());
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn swapping_the_roots_preserves_the_field_owner_for_the_return() {
    let source = AFTER_FIELD
        .replace(
            "inspect(original.id, unrelated)",
            "inspect(unrelated.id, original)",
        )
        .replace("return original", "return unrelated");
    let (input, _) = project_with_parameters(&source, "transfer").unwrap();
    assert_eq!(check_flow(input), Ok(()));
    let moved = source.replace("return unrelated", "return original");
    let start = moved.rfind("original").unwrap();
    let (input, _) = project_with_parameters(&moved, "transfer").unwrap();
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: site(start, start + "original".len()),
            conflict: None,
        })
    );
}

#[test]
fn identically_named_fields_keep_the_borrowed_receivers_declaration_byte_span() {
    let source = "// 同名字段 🍂
class First(val id: Int)
class Second(val id: Int)
fun inspect(borrow value: Int, own taken: First): Unit {}
fun transfer(): Second {
    val first = First(1)
    val second = Second(2)
    inspect(second.id, first)
    return second
}
";
    let (input, _) = project_with_parameters(source, "transfer").unwrap();
    let steps = &input.blocks[0].statements;
    let Op::CallSharedFieldOwn {
        arguments: [shared, owned],
        field,
        ..
    } = &steps[2].op
    else {
        panic!("expected the field of the second local")
    };
    assert_ne!(input.locals[0].ty, input.locals[1].ty);
    assert_eq!(
        (field.owner, field.span),
        (input.locals[1].ty, site(63, 65))
    );
    assert_eq!((shared.local, shared.span), (1, site(219, 228)));
    assert_eq!((owned.local, owned.span), (0, site(230, 235)));
    assert!(matches!(steps[3].op, Op::Move(1)));
    assert_eq!(steps[3].span, site(248, 254));
    assert_eq!(check_flow(input), Ok(()));
}

#[test]
fn the_direct_call_and_a_computed_borrow_cannot_be_misrepresented_as_a_stored_field() {
    let (direct, _) = project_with_parameters(AFTER, "transfer").unwrap();
    assert!(matches!(
        direct.blocks[0].statements[2].op,
        Op::CallUnit { .. }
    ));
    let computed = AFTER_FIELD.replace("original.id, unrelated", "original.id + 1, unrelated");
    assert!(project_with_parameters(&computed, "transfer").is_err());
}

#[test]
fn conflict_anchors_follow_renamed_fields_and_reordered_declarations() {
    let renamed = DURING_FIELD
        .replace("id", "number")
        .replace("original", "carried");
    let reordered = DURING_FIELD.replace(
        "val original = Resource(1)\n    val unrelated = Resource(2)",
        "val unrelated = Resource(2)\n    val original = Resource(1)",
    );
    for (source, field_use, root_name, slot) in [
        (renamed.as_str(), "carried.number", "carried", 0),
        (reordered.as_str(), "original.id", "original", 1),
    ] {
        let (input, params) = project_with_parameters(source, "transfer").unwrap();
        let origin = source.rfind(field_use).unwrap();
        let primary = source[origin..].find(", ").unwrap() + origin + 2;
        let parameter = source.find("own second: Resource").unwrap();
        assert_eq!(
            params[1],
            site(parameter, parameter + "own second: Resource".len())
        );
        assert_eq!(
            check_flow(input),
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: slot,
                span: site(primary, primary + root_name.len()),
                conflict: Some(site(origin, origin + field_use.len())),
            })
        );
    }
}

#[test]
fn a_field_call_and_fresh_assignment_preserve_the_returned_roots_availability() {
    for (borrowed, owned) in [("original", "unrelated"), ("unrelated", "original")] {
        for (target, slot) in [("original", 0), ("unrelated", 1)] {
            let assignment = format!("{target} = Resource(3)");
            for (returned, returned_slot) in [("original", 0), ("unrelated", 1)] {
                let source = AFTER_FIELD
                    .replace(&format!("val {target} ="), &format!("var {target} ="))
                    .replace(
                        "inspect(original.id, unrelated)",
                        &format!("inspect({borrowed}.id, {owned})"),
                    )
                    .replace(
                        "return original",
                        &format!("// 更新字段调用后的根\n    {assignment}\n    return {returned}"),
                    );
                let (input, _) = project_with_parameters(&source, "transfer").unwrap();
                assert!(input.locals[slot].mutable && !input.locals[1 - slot].mutable);
                let steps = &input.blocks[0].statements;
                assert_eq!(steps.len(), 5);
                assert!(matches!(steps[3].op, Op::ReplaceFresh(id) if id == slot));
                assert_eq!(&source[steps[3].span.start..steps[3].span.end], assignment);
                let expected = if returned == owned && target != owned {
                    let start = source.rfind(returned).unwrap();
                    Err(Failure::Reject {
                        code: "MOVE_UNAVAILABLE",
                        local: returned_slot,
                        span: site(start, start + returned.len()),
                        conflict: None,
                    })
                } else {
                    Ok(())
                };
                assert_eq!(check_flow(input), expected, "{source}");
            }
        }
    }
}

fn first_handoff(source: &str, name: &str) -> Span {
    let start = source.find(&format!(".id, {name})")).unwrap() + ".id, ".len();
    site(start, start + name.len())
}

#[test]
fn moving_a_root_after_field_handoff_preserves_the_rhs_and_return_diagnostic_sites() {
    let names = ["original", "unrelated"];
    for owned in 0..2 {
        let call = format!("inspect({}.id, {})", names[1 - owned], names[owned]);
        for (from, rhs) in names.iter().enumerate() {
            for (to, target) in names.iter().enumerate() {
                let assignment = format!("{target} = {rhs}");
                for (returned, name) in names.iter().enumerate() {
                    let source = AFTER_FIELD
                        .replace("inspect(original.id, unrelated)", &call)
                        .replace(&format!("val {target} ="), &format!("var {target} ="))
                        .replace(
                            "return original",
                            &format!("{assignment}\n    return {name}"),
                        );
                    let (input, _) = project_with_parameters(&source, "transfer").unwrap();
                    let steps = &input.blocks[0].statements;
                    assert_eq!(steps.len(), 5);
                    let assignment_end = source.find(&assignment).unwrap() + assignment.len();
                    let rhs_span = site(assignment_end - rhs.len(), assignment_end);
                    assert_eq!(
                        steps[3].span,
                        site(assignment_end - assignment.len(), assignment_end)
                    );
                    let Op::ReplaceFrom {
                        source: arg,
                        to: dest,
                    } = &steps[3].op
                    else {
                        panic!("expected a move from the resolved RHS in {source}");
                    };
                    assert_eq!((arg.local, arg.span, *dest), (from, rhs_span, to));

                    // 已交付的 RHS 在赋值处失败，包括自赋值。成功后仅目标仍持有实例。
                    let failure = if from == owned {
                        Some((from, rhs_span))
                    } else if returned != to {
                        let start = source.rfind(name).unwrap();
                        Some((returned, site(start, start + name.len())))
                    } else {
                        None
                    };
                    let expected = failure.map_or(Ok(()), |(local, span)| {
                        Err(Failure::Reject {
                            code: "MOVE_UNAVAILABLE",
                            local,
                            span,
                            conflict: None,
                        })
                    });
                    let handoff = first_handoff(&source, names[owned]);
                    let prior = if from == owned {
                        // RHS 和返回都读空槽时，即使同源也有两处失败。
                        (returned != owned).then_some(handoff)
                    } else if returned == to {
                        None
                    } else if from == to {
                        Some(handoff) // 自赋值保留实例，另一根只在调用处交付过。
                    } else {
                        Some(rhs_span)
                    };
                    assert_eq!(unique_prior_move(&input), Ok(prior), "{source}");
                    assert_eq!(check_flow(input), expected, "{source}");
                }
            }
        }
    }
}

#[test]
fn replacement_does_not_erase_a_loan_conflict_or_hide_an_unprojected_effect() {
    let source = DURING_FIELD
        .replace("val original =", "var original =")
        .replace(
            "return unrelated",
            "original = Resource(3)\n    return unrelated",
        );
    for source in [&source, &source.replace("Resource(3)", "unrelated")] {
        let (input, _) = project_with_parameters(source, "transfer").unwrap();
        assert!(matches!(
            check_flow(input),
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                ..
            })
        ));
    }

    let source = AFTER_FIELD
        .replace("val unrelated =", "var unrelated =")
        .replace(
            "return original",
            "unrelated = Resource(3)\n    return unrelated",
        );
    let other_class = format!("class Packet(val id: Int)\n{source}")
        .replace("own second: Resource", "own second: Packet")
        .replace("fun transfer(): Resource", "fun transfer(): Packet")
        .replace("unrelated = Resource(", "unrelated = Packet(");
    assert_eq!(
        check_flow(project_with_parameters(&other_class, "transfer").unwrap().0),
        Ok(())
    );
    for unsupported in [
        other_class.replace("Packet(3)", "Resource(3)"),
        source.replace("var unrelated =", "val unrelated ="),
        AFTER_FIELD.replace("val unrelated =", "var unrelated ="),
        AFTER.replace("val unrelated =", "var unrelated ="),
        source
            .replace("borrow first: Int", "borrow first: Resource")
            .replace("inspect(original.id,", "inspect(original,"),
        source
            .replace("class Resource(val id:", "class Resource(var id:")
            .replace("unrelated = Resource(3)", "original.id = 3"),
        other_class.replace("Packet(3)", "original"),
        source.replace("unrelated = Resource(3)", "original.id = unrelated.id"),
        source.replace("Resource(3)", "(original)"),
        source.replace("Resource(3)", "if (true) { original } else { unrelated }"),
        source.replace("Resource(3)", "Resource(original.id)"),
        source.replace("Resource(3)", "Resource(id = 3)"),
        source.replace("Resource(3)", "make()") + "\nfun make(): Resource = Resource(3)",
        source.replace("Resource(3)", "Resource(3)\n    unrelated = Resource(4)"),
    ] {
        assert!(
            project_with_parameters(&unsupported, "transfer").is_err(),
            "{unsupported}"
        );
    }
}

fn two_calls(first_own: usize, fresh: usize, second_own: usize, returned: usize) -> String {
    let names = ["original", "unrelated"];
    let call = |own: usize| format!("inspect({}.id, {})", names[1 - own], names[own]);
    AFTER_FIELD
        .replace(
            &format!("val {} =", names[fresh]),
            &format!("var {} =", names[fresh]),
        )
        .replace("inspect(original.id, unrelated)", &call(first_own))
        .replace(
            "return original",
            &format!(
                "{} = Resource(3)\n    {}\n    return {}",
                names[fresh],
                call(second_own),
                names[returned]
            ),
        )
}

fn compare_field_diagnostics(source: &str, errors: &[crate::whole_call_input::LocatedRejection]) {
    use crate::compare::{Comparison, compare_diagnostics};
    let expected = errors.iter().map(|d| {
        let (code, origin) = match d.rejection.code {
            "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE" => {
                assert_eq!(d.rejection.conflict, None);
                ("L0131", d.rejection.prior_move.expect("successful handoff"))
            }
            "LOAN_CONFLICT" => {
                assert_eq!(d.rejection.prior_move, None);
                ("L0135", d.rejection.conflict.expect("active loan"))
            }
            code => panic!("unexpected field diagnostic {code}"),
        };
        (code, d.primary, origin, d.parameter)
    });
    assert_eq!(
        compare_diagnostics(source, expected),
        Ok(Comparison::Match),
        "{source}"
    );
}

#[test]
fn a_parameter_label_is_required_only_at_the_call() {
    use crate::compare::{Comparison, compare_diagnostics};
    let text = two_calls(0, 1, 1, 1);
    let projected = crate::whole_call_input::projection(&text, "transfer").unwrap();
    let errors = projected.diagnostics().unwrap();
    let [field, returned] = &errors[..] else {
        panic!("{errors:?}")
    };
    let formal = Some(field.parameter.unwrap());
    for (call_label, return_label) in [(None, None), (formal, formal)] {
        let wrong = [
            (
                "L0131",
                field.primary,
                field.rejection.prior_move.unwrap(),
                call_label,
            ),
            (
                "L0131",
                returned.primary,
                returned.rejection.prior_move.unwrap(),
                return_label,
            ),
        ];
        assert!(matches!(
            compare_diagnostics(&text, wrong.into_iter()),
            Ok(Comparison::Different(_))
        ));
    }
}

#[test]
fn a_conflicting_move_leaves_the_root_available_for_return() {
    let text = DURING_FIELD.replace("return unrelated", "return original");
    let projected = crate::whole_call_input::projection(&text, "transfer").unwrap();
    let errors = projected.diagnostics().unwrap();
    let [call] = &errors[..] else {
        panic!("{errors:?}")
    };
    assert_eq!(call.rejection.code, "LOAN_CONFLICT");
    assert_eq!(call.parameter, Some(site(60, 80)));
    compare_field_diagnostics(&text, &errors);
}

#[test]
fn a_later_handoff_after_a_conflict_explains_the_failed_return() {
    // 只回填另一个根。original 在第一次调用中交付失败，第二次才移出。
    let text = two_calls(1, 1, 0, 0).replace(
        "inspect(original.id, unrelated)",
        "inspect(original.id, original)",
    );
    let projected = crate::whole_call_input::projection(&text, "transfer").unwrap();
    let errors = projected.diagnostics().unwrap();
    let [call, returned] = &errors[..] else {
        panic!("{errors:?}")
    };
    assert_eq!(call.rejection.code, "LOAN_CONFLICT");
    assert_eq!(returned.rejection.code, "MOVE_UNAVAILABLE");
    let start = text.rfind("original)").unwrap();
    assert_eq!(
        returned.rejection.prior_move,
        Some(site(start, start + "original".len()))
    );
    assert_eq!(returned.parameter, None);
    compare_field_diagnostics(&text, &errors);
}

#[test]
fn a_second_field_call_uses_the_current_value_and_its_actual_argument_sites() {
    let names = ["original", "unrelated"];
    for first in 0..2 {
        for fresh in 0..2 {
            for own in 0..2 {
                for returned in 0..2 {
                    let source = two_calls(first, fresh, own, returned);
                    let projected =
                        super::whole_call_input::projection(&source, "transfer").unwrap();
                    compare_field_diagnostics(&source, &projected.diagnostics().unwrap());
                    let (input, spans) = (projected.input, projected.parameters);
                    assert_eq!(spans, [site(41, 58), site(60, 80)]);
                    assert_eq!(input.callees.len(), 1);
                    assert_eq!(input.types, [TypeClass::PureMoveOnly, TypeClass::Copyable]);
                    let steps = &input.blocks[0].statements;
                    assert_eq!(steps.len(), 6);
                    assert!(matches!(steps[3].op, Op::ReplaceFresh(slot) if slot == fresh));
                    let call = format!("inspect({}.id, {})", names[1 - own], names[own]);
                    let start = source.rfind(&call).unwrap();
                    assert_eq!(steps[4].span, site(start, start + call.len()));
                    let Op::CallSharedFieldOwn {
                        callee,
                        arguments: [a, b],
                        field,
                    } = &steps[4].op
                    else {
                        panic!("expected second field call")
                    };
                    assert_eq!((*callee, a.local, b.local, field.ty), (0, 1 - own, own, 1));
                    let shared = start + "inspect(".len();
                    let owned = shared + names[1 - own].len() + ".id, ".len();
                    assert_eq!(a.span, site(shared, shared + names[1 - own].len() + 3));
                    assert_eq!(b.span, site(owned, owned + names[own].len()));
                    let failed = if fresh != first {
                        if own == first {
                            Some(("MOVE_UNAVAILABLE", b.local, b.span))
                        } else {
                            Some(("LOAN_UNAVAILABLE", a.local, a.span))
                        }
                    } else if returned == own {
                        let at = source.rfind(names[returned]).unwrap();
                        Some((
                            "MOVE_UNAVAILABLE",
                            returned,
                            site(at, at + names[returned].len()),
                        ))
                    } else {
                        None
                    };
                    let prior = if fresh == first {
                        // 回填抹去首次交付，返回空槽只能追到第二次调用。
                        (returned == own).then_some(site(owned, owned + names[own].len()))
                    } else if own == first && returned != first {
                        Some(first_handoff(&source, names[first]))
                    } else {
                        // 第二次调用失败后，返回也失败。
                        None
                    };
                    assert_eq!(unique_prior_move(&input), Ok(prior), "{source}");
                    assert_eq!(
                        check_flow(input).err(),
                        failed.map(|(code, local, span)| Failure::Reject {
                            code,
                            local,
                            span,
                            conflict: None
                        }),
                        "{source}"
                    );
                }
            }
        }
    }
}

#[test]
fn moving_the_survivor_cannot_supply_two_roots_for_the_next_call() {
    let names = ["original", "unrelated"];
    for first in 0..2 {
        for (from, rhs) in names.iter().enumerate() {
            for (to, target) in names.iter().enumerate() {
                for own in 0..2 {
                    for returned in 0..2 {
                        let source =
                            two_calls(first, to, own, returned).replace("Resource(3)", rhs);
                        let (result, member) =
                            check_with_field_location(&source, "transfer").unwrap();
                        // 首次调用后只剩一个实例。有效赋值把它放到目标槽，另一槽必为空。
                        let (code, local, span, name) = if from == first {
                            let assignment = format!("{target} = {rhs}");
                            let end = source.find(&assignment).unwrap() + assignment.len();
                            ("MOVE_UNAVAILABLE", from, site(end - rhs.len(), end), None)
                        } else if own == to {
                            let root = 1 - own;
                            let place = format!("{}.id", names[root]);
                            let start = source.rfind(&place).unwrap();
                            let end = start + place.len();
                            (
                                "LOAN_UNAVAILABLE",
                                root,
                                site(start, end),
                                Some(site(end - 2, end)),
                            )
                        } else {
                            let arg = format!(", {})", names[own]);
                            let start = source.rfind(&arg).unwrap() + ", ".len();
                            (
                                "MOVE_UNAVAILABLE",
                                own,
                                site(start, start + names[own].len()),
                                None,
                            )
                        };
                        assert_eq!(
                            result,
                            Err(Failure::Reject {
                                code,
                                local,
                                span,
                                conflict: None
                            }),
                            "{source}"
                        );
                        assert_eq!(member, name, "{source}");
                    }
                }
            }
        }
    }
}

#[test]
fn same_root_after_transfer_distinguishes_a_conflict_from_an_empty_field_read() {
    let source = two_calls(1, 1, 1, 0).replace("Resource(3)", "original");
    let (prefix, _) = source.rsplit_once("inspect(").unwrap();
    for (local, root) in ["original", "unrelated"].into_iter().enumerate() {
        let source = format!("{prefix}inspect({root}.id, {root})\n    return original\n}}");
        let start = prefix.len() + "inspect(".len();
        let end = start + root.len() + ".id".len();
        let field = site(start, end);
        let owned = site(end + 2, end + 2 + root.len());
        let (result, member) = check_with_field_location(&source, "transfer").unwrap();
        // original 已移空，读取字段即失败。unrelated 仍持值，失败发生在交付。
        let (code, span, conflict, name) = if root == "original" {
            ("LOAN_UNAVAILABLE", field, None, Some(site(end - 2, end)))
        } else {
            ("LOAN_CONFLICT", owned, Some(field), None)
        };
        assert_eq!(
            result,
            Err(Failure::Reject {
                code,
                local,
                span,
                conflict
            })
        );
        assert_eq!(member, name);
    }
}

#[test]
fn the_repeated_field_call_resolves_its_own_field_and_requires_the_same_declaration() {
    let source = two_calls(1, 1, 1, 0);
    let first = "inspect(original.id, unrelated)";
    let second = source.rfind(first).unwrap();
    let edit = |new: &str| {
        format!(
            "{}{}{}",
            &source[..second],
            new,
            &source[second + first.len()..]
        )
    };
    let nominal = |s: String| {
        format!("// 同名字段\nclass Packet(val id: Int)\n{s}")
            .replace("own second: Resource", "own second: Packet")
            .replace("unrelated = Resource(", "unrelated = Packet(")
    };
    let example = nominal(edit("inspect(unrelated.id, unrelated)"));
    let (input, _) = project_with_parameters(&example, "transfer").unwrap();
    for (at, owner, declaration) in [(2, 0, "class Resource(val "), (4, 1, "class Packet(val ")] {
        let Op::CallSharedFieldOwn { field, .. } = &input.blocks[0].statements[at].op else {
            panic!("expected field call")
        };
        let start = example.find(declaration).unwrap() + declaration.len();
        assert_eq!(
            (field.owner, field.ty, field.span),
            (owner, 2, site(start, start + 2))
        );
    }
    assert_eq!(input.types.len(), 3);
    for unsupported in [
        source.replace("    unrelated = Resource(3)\n", ""),
        edit("other(original.id, unrelated)")
            + "\nfun other(borrow first: Int, own second: Resource): Unit {}",
        nominal(edit("inspect(unrelated.id, original)"))
            + "\nfun inspect(borrow first: Int, own second: Resource): Unit {}",
        edit("inspect(original, unrelated)")
            + "\nfun inspect(borrow first: Resource, own second: Resource): Unit {}",
        edit("inspect(second = unrelated, first = original.id)"),
        edit(&format!("{first}\n    {first}")),
    ] {
        assert!(
            project_with_parameters(&unsupported, "transfer").is_err(),
            "{unsupported}"
        );
    }
}

#[test]
fn only_an_unavailable_field_read_exposes_the_member_name_for_native_comparison() {
    for (moved, root) in [(0, "original"), (1, "unrelated")] {
        for returned in 0..2 {
            let source = two_calls(moved, 1 - moved, 1 - moved, returned)
                .replace(".id", ". /* memberCode 🍂 */ memberCode")
                .replace("val id:", "val memberCode:");
            let read = source.rfind(&format!("{root}.")).unwrap();
            let member = source[read..].find("memberCode,").unwrap() + read;
            let end = member + "memberCode".len();
            let (result, native_primary) = check_with_field_location(&source, "transfer").unwrap();
            assert_eq!(
                result,
                Err(Failure::Reject {
                    code: "LOAN_UNAVAILABLE",
                    local: moved,
                    span: site(read, end),
                    conflict: None,
                })
            );
            assert_eq!(native_primary, Some(site(member, end)));
        }
    }

    for control in [
        DURING_FIELD.to_string(),
        two_calls(0, 1, 0, 0),
        two_calls(0, 0, 1, 1),
        two_calls(0, 0, 1, 0),
    ] {
        let expected = check_flow(project_with_parameters(&control, "transfer").unwrap().0);
        assert_eq!(
            check_with_field_location(&control, "transfer").unwrap(),
            (expected, None)
        );
    }
}

mod lexical {
    use super::{AFTER_FIELD, DURING_FIELD, project_with_parameters, site};
    use crate::{AFTER, host, project};
    use koven_offline_kernel::{
        Failure,
        cleanup::trace::{self, Disposition::*},
        input::TypeClass::{Copyable, LexicalResource, PureMoveOnly},
        ownership::check_flow,
    };

    fn resource(source: &str) -> String {
        source.replace(
            "class Resource(val id: Int)",
            "class Resource(val id: Int) { deinit() {} }",
        )
    }

    #[test]
    fn unavailable_resource_field_and_return_can_have_different_origins() {
        for first in 0..2 {
            for returned in 0..2 {
                let other = 1 - first;
                let text = resource(&super::two_calls(first, other, other, returned));
                let projected = crate::whole_call_input::projection(&text, "transfer").unwrap();
                let errors = projected.diagnostics().unwrap();
                let [field, result] = &errors[..] else {
                    panic!("{errors:?}")
                };
                assert_ne!(field.primary, field.rejection.span);
                assert!(field.parameter.is_some());
                assert_eq!(result.parameter, None);
                assert_eq!(
                    field.rejection.prior_move == result.rejection.prior_move,
                    first == returned
                );
                super::compare_field_diagnostics(&text, &errors);
            }
        }
    }

    #[test]
    fn repeated_field_calls_deliver_two_distinct_instances_of_the_same_slot() {
        let text = resource(&super::two_calls(1, 1, 1, 0));
        let input = project(&text, "transfer").unwrap();
        assert_eq!(input.types, [LexicalResource, Copyable]);
        let events = trace::replay(&input, &[0]).unwrap();
        assert_eq!(
            events
                .iter()
                .map(|e| (
                    e.statement,
                    e.disposition,
                    e.owner,
                    e.instance.site.init_index
                ))
                .collect::<Vec<_>>(),
            [
                (2, Own { argument: 1 }, 1, 1),
                (4, Own { argument: 1 }, 1, 3),
                (5, Move, 0, 0)
            ]
        );
    }

    #[test]
    fn a_refilled_slot_and_an_overwritten_owner_have_different_cleanup_sites() {
        let own = (Own { argument: 1 }, 1, 1);
        for (target, expected) in [
            ("unrelated", vec![own, (Move, 0, 0), (Return, 1, 3)]),
            ("original", vec![own, (Overwrite, 0, 0), (Move, 0, 3)]),
        ] {
            let text = resource(AFTER_FIELD)
                .replace(&format!("val {target} ="), &format!("var {target} ="))
                .replace(
                    "return original",
                    &format!("{target} = Resource(3)\n    return original"),
                );
            let input = project(&text, "transfer").unwrap();
            assert_eq!(input.types, [LexicalResource, Copyable]);
            let events = trace::replay(&input, &[0]).unwrap();
            assert_eq!(
                events
                    .iter()
                    .map(|e| (e.disposition, e.owner, e.instance.site.init_index))
                    .collect::<Vec<_>>(),
                expected
            );
        }
        let (input, formals) =
            project_with_parameters(&resource(DURING_FIELD), "transfer").unwrap();
        assert_eq!(formals[1], site(76, 96));
        assert_eq!(
            trace::replay(&input, &[0]),
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 0,
                span: site(223, 231),
                conflict: Some(site(210, 221)),
            })
        );
    }

    #[test]
    fn each_nominal_root_keeps_its_own_phase_two_resource_class() {
        let pair = format!(
            "class Packet(val id: Int)\n{}",
            AFTER_FIELD
                .replace("own second: Resource", "own second: Packet")
                .replace("unrelated = Resource(2)", "unrelated = Packet(2)")
        );
        for (left, right) in [(true, false), (false, true), (true, true)] {
            let mut text = pair.clone();
            if left {
                text = resource(&text);
            }
            if right {
                text = text.replace(
                    "class Packet(val id: Int)",
                    "class Packet(val id: Int) { deinit() {} }",
                );
            }
            let input = project(&text, "transfer").unwrap();
            let class = |is_resource| {
                if is_resource {
                    LexicalResource
                } else {
                    PureMoveOnly
                }
            };
            assert_eq!(input.types, [class(left), class(right), Copyable]);
            assert_eq!(check_flow(input.clone()), Ok(()));
            let events = trace::replay(&input, &[0]).unwrap();
            let mut expected = Vec::new();
            if right {
                expected.push((Own { argument: 1 }, 1));
            }
            if left {
                expected.push((Move, 0));
            }
            assert_eq!(
                events
                    .iter()
                    .map(|e| (e.disposition, e.owner))
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }

    #[test]
    fn neither_effectful_bodies_nor_whole_calls_enter_the_field_slice() {
        for text in [
            resource(AFTER_FIELD).replace("deinit() {}", "deinit() { println(\"drop\") }"),
            resource(AFTER),
        ] {
            host::with_source(&text, |_, _, _| Ok(())).unwrap();
            assert!(project(&text, "transfer").is_err());
        }
    }
}
