//! SPEC-0203 nullable branch views preserve the original owner's capabilities.

#[path = "ownership_nullable_when/partial_own_call.rs"]
mod partial_own_call;

#[path = "ownership_nullable_when/projection_proof.rs"]
mod projection_proof;

#[path = "ownership_nullable_when/retained_boundaries.rs"]
mod retained_boundaries;

use lang_frontend::{
    ownership_checking::{
        CompilationUnitOwnership, LoanKind, OwnershipBindingKind, UnitDropPoint, UnitDropTarget,
        UnitLoanTarget,
    },
    parser::{Expression, ParsedFile},
    source::SourceMap,
    type_checking::{UnitExpressionId, UnitNullableWhenDomain, standard_environments},
};

#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

#[path = "support/nullable_ownership_unit.rs"]
mod nullable_unit;

#[path = "ownership_nullable_when/replacement_proof.rs"]
mod replacement_proof;

#[path = "ownership_nullable_when/copy_while_shared.rs"]
mod copy_while_shared;

fn checked_nullable_unit(text: &str) -> [CompilationUnitOwnership; 2] {
    [false, true].map(|rooted| {
        let (_, _, owned) = nullable_unit::checked(
            text,
            "nullable-ownership.ko",
            rooted,
            standard_environments(),
        );
        assert!(
            owned.diagnostics().is_empty(),
            "{text}: {:?}",
            owned.diagnostics()
        );
        assert!(
            owned.deferred().is_empty(),
            "{text}: {:?}",
            owned.deferred()
        );
        owned
    })
}

fn control_transfer(
    sources: &SourceMap,
    parsed: &ParsedFile,
    control: UnitExpressionId,
    spelling: &str,
) -> UnitDropPoint {
    let (expression, _) = parsed
        .ast()
        .expressions()
        .iter()
        .find(|(_, node)| {
            matches!(
                node.payload(),
                Expression::Return { .. } | Expression::Break { .. } | Expression::Continue { .. }
            ) && sources.slice(node.span()) == Ok(spelling)
        })
        .expect("original exit expression");
    UnitDropPoint::ControlTransfer(UnitExpressionId::new(control.source_unit(), expression))
}

fn assert_no_when_branch_drops(owned: &CompilationUnitOwnership, control: UnitExpressionId) {
    assert!(
        owned.drops().iter().all(|drop| !matches!(
            drop.point(),
            UnitDropPoint::BranchEntry { control: actual, .. }
                | UnitDropPoint::BranchExit { control: actual, .. } if actual == control
        )),
        "neither branch publishes cleanup: {:?}",
        owned.drops()
    );
}

#[test]
fn transferred_result_owner_gets_its_own_normal_drop() {
    use lang_frontend::{parser::Statement, type_checking::UnitStatementId};

    let text = "class Node {}\nfun test(own x: Node?): Unit { val result = when (x) { null -> Node(); else -> x } }";
    for rooted in [false, true] {
        let (sources, parsed, owned, _, typed) = nullable_unit::checked_with_evidence(
            text,
            "nullable-ownership.ko",
            rooted,
            standard_environments(),
        );
        let [plan] = owned.nullable_whens() else {
            panic!("one checked nullable branch plan")
        };
        let descriptor = plan.descriptor();
        let control = descriptor.expression();
        let root = plan.source_place().unwrap().root();
        let [proof] = typed.types().nullable_when_uses() else {
            panic!("one extracted value")
        };
        assert_eq!(
            (
                proof.control(),
                proof.subject(),
                proof.symbol(),
                proof.entry_index()
            ),
            (control, descriptor.subject(), root, 1)
        );
        assert_ne!(proof.expression(), proof.subject());
        assert!(plan.entries().iter().all(|branch| branch.falls_through()));
        let (statement, _) = parsed
            .ast()
            .statements()
            .iter()
            .find(|(_, node)| {
                matches!(node.payload(), Statement::LocalVariable { .. })
                    && sources
                        .slice(node.span())
                        .is_ok_and(|text| text.starts_with("val result = when"))
            })
            .expect("local result initializer");
        let [empty_root, result] = owned.drops() else {
            panic!("two distinct cleanup points: {:?}", owned.drops())
        };
        assert_eq!(empty_root.target(), UnitDropTarget::Named(root));
        assert_eq!(
            empty_root.point(),
            UnitDropPoint::BranchExit { control, branch: 0 }
        );
        let UnitDropTarget::Named(result_symbol) = result.target() else {
            panic!("the joined result owns one cleanup")
        };
        assert_ne!(result_symbol, root);
        assert_eq!(result_symbol.source_unit(), control.source_unit());
        assert_eq!(sources.slice(result.value_origin()), Ok("result"));
        assert_eq!(
            result.point(),
            UnitDropPoint::AfterStatement(UnitStatementId::new(control.source_unit(), statement))
        );
        assert!(!result.is_conditional_temporary());
        // Unit joins the actual selected value before cleanup, rather than keeping two
        // conditional drops for the local. Neither branch drops the delivered value.
        assert!(owned.loans().is_empty());
        assert!(owned.deferred().is_empty());
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn named_subject_stays_live_for_future_loop_iterations() {
    for owned in checked_nullable_unit(
        "class Node {}\nfun read(x: Node): Unit {}\nfun test(flag: Boolean, own x: Node?): Unit { while (flag) { val result = when (x) { null -> {}; else -> read(x) } } }",
    ) {
        let [plan] = owned.nullable_whens() else {
            panic!("one nullable when");
        };
        assert_no_when_branch_drops(&owned, plan.descriptor().expression());
        let root = plan.source_place().expect("named subject").root();
        let points: Vec<_> = owned
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Named(root))
            .map(|drop| drop.point())
            .collect();
        assert!(
            matches!(points.as_slice(), [UnitDropPoint::LoopExit(loop_id)]
            if loop_id.source_unit() == plan.descriptor().expression().source_unit()),
            "the owner must survive the loop backedge: {points:?}"
        );
    }
}

#[test]
fn earlier_borrow_argument_temporary_is_cleaned_on_later_control_transfer() {
    for (body, spelling) in [
        (
            "fun test(y: Int?): Unit = outer(Node(), when (y) { null -> {}; else -> return })",
            "return",
        ),
        (
            "fun test(y: Int?): Unit { loop { val result = outer(Node(), when (y) { null -> {}; else -> break }) } }",
            "break",
        ),
        (
            "fun test(y: Int?): Unit { loop { val result = outer(Node(), when (y) { null -> {}; else -> continue }) } }",
            "continue",
        ),
    ] {
        let text =
            format!("class Node {{}}\nfun outer(x: Node, own result: Unit): Unit {{}}\n{body}");
        for rooted in [false, true] {
            let (sources, parsed, owned) = nullable_unit::checked(
                &text,
                "nullable-ownership.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                owned.diagnostics().is_empty(),
                "{body}: {:?}",
                owned.diagnostics()
            );
            assert!(
                owned.deferred().is_empty(),
                "{body}: {:?}",
                owned.deferred()
            );
            let [plan] = owned.nullable_whens() else {
                panic!("one nullable when: {body}");
            };
            let transfer =
                control_transfer(&sources, &parsed, plan.descriptor().expression(), spelling);
            let ends: Vec<_> = owned
                .direct_call_loan_ends()
                .iter()
                .filter(|end| end.point() == transfer)
                .collect();
            let [end] = ends.as_slice() else {
                panic!("one actual loan end at {spelling}: {ends:?}");
            };
            let loan = end.loan();
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(loan.target(), &UnitLoanTarget::Temporary(loan.argument()));
            let argument_span = parsed
                .ast()
                .expressions()
                .get(loan.argument().expression())
                .unwrap()
                .span();
            assert_eq!(sources.slice(argument_span), Ok("Node()"));
            assert_eq!(end.preceding_drops(), 0);
            let points: Vec<_> = owned
                .drops()
                .iter()
                .filter(|drop| drop.target() == UnitDropTarget::Temporary(loan.argument()))
                .map(|drop| drop.point())
                .collect();
            assert_eq!(points.len(), 2, "{body}: {points:?}");
            assert!(points.contains(&transfer));
            assert!(points.contains(&UnitDropPoint::CallReturn(loan.call())));
        }
    }
}

#[test]
fn earlier_borrowed_root_survives_later_when_until_call_return() {
    for owned in checked_nullable_unit(
        "class Node {}\nfun outer(x: Node, own result: Unit): Unit {}\nfun test(own x: Node, y: Int?): Unit = outer(x, when (y) { null -> {}; else -> {} })",
    ) {
        let [plan] = owned.nullable_whens() else {
            panic!("one nullable when");
        };
        assert_no_when_branch_drops(&owned, plan.descriptor().expression());
        assert!(plan.entries().iter().all(|entry| entry.falls_through()));
        let [end] = owned.direct_call_loan_ends() else {
            panic!("one actual Shared loan end");
        };
        let UnitLoanTarget::Place(place) = end.loan().target() else {
            panic!("earlier argument borrows the named root");
        };
        assert!(place.is_root());
        assert_eq!(end.loan().kind(), LoanKind::Shared);
        assert_eq!(
            end.loan().call().source_unit(),
            plan.descriptor().expression().source_unit()
        );
        assert_eq!(end.point(), UnitDropPoint::CallReturn(end.loan().call()));
        assert_eq!(end.preceding_drops(), 0);
        let points: Vec<_> = owned
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Named(place.root()))
            .map(|drop| drop.point())
            .collect();
        assert_eq!(
            points,
            [end.point()],
            "the root survives until the outer loan ends"
        );
    }
}

#[test]
fn element_subject_read_still_checks_an_active_exclusive_loan() {
    for rooted in [false, true] {
        let checked = |text: &str| {
            nullable_unit::checked(
                text,
                "nullable-ownership.ko",
                rooted,
                standard_environments(),
            )
            .2
        };

        let owned = checked(
            "class Node {}\nfun check(inout xs: List<Node?>, own result: Unit): Unit {}\nfun test(own input: List<Node?>): Unit { var xs = input; val result = check(&xs, when (xs[0]) { null -> {}; else -> {} }) }",
        );
        let codes: Vec<_> = owned
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(
            codes,
            ["L0135"],
            "a read-only subject must not bypass loan conflicts"
        );
        assert!(owned.nullable_whens().is_empty());
    }
}

#[test]
fn temporary_subject_cleanup_follows_return_and_loop_transfer_edges() {
    for (body, transfer) in [
        (
            "fun test(): Int = when (make()) { null -> 0; else -> return 1 }",
            "return 1",
        ),
        (
            "fun test(): Unit { loop { val selected = when (make()) { null -> {}; else -> break } } }",
            "break",
        ),
        (
            "fun test(): Unit { loop { val selected = when (make()) { null -> {}; else -> continue } } }",
            "continue",
        ),
    ] {
        let text = format!("class Node {{}}\nfun make(): Node? = Node()\n{body}");
        for rooted in [false, true] {
            let (sources, parsed, owned) = nullable_unit::checked(
                &text,
                "nullable-ownership.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                owned.diagnostics().is_empty(),
                "{body}: {:?}",
                owned.diagnostics()
            );
            assert!(
                owned.deferred().is_empty(),
                "{body}: {:?}",
                owned.deferred()
            );
            let [plan] = owned.nullable_whens() else {
                panic!("one nullable when: {body}");
            };
            let [normal, exit] = plan.entries() else {
                panic!("both entries analyzed: {body}");
            };
            assert!(normal.falls_through());
            assert_eq!(
                (exit.falls_through(), exit.breaks(), exit.continues()),
                (false, transfer == "break", transfer == "continue")
            );
            let control = plan.descriptor().expression();
            let subject = plan.descriptor().subject();
            let expected_exit = control_transfer(&sources, &parsed, control, transfer);
            let drops: Vec<_> = owned
                .drops()
                .iter()
                .filter(|drop| drop.target() == UnitDropTarget::Temporary(subject))
                .collect();
            assert_eq!(drops.len(), 2, "{body}: {drops:?}");
            let subject_span = parsed
                .ast()
                .expressions()
                .get(subject.expression())
                .unwrap()
                .span();
            assert!(drops.iter().all(|drop| drop.value_origin() == subject_span));
            assert!(
                drops
                    .iter()
                    .any(|drop| drop.point() == UnitDropPoint::AfterExpression(control))
            );
            assert!(drops.iter().any(|drop| drop.point() == expected_exit));
        }
    }
}

#[test]
fn abort_does_not_unwind_the_held_temporary_subject() {
    for owned in checked_nullable_unit(
        "class Node {}\nfun make(): Node? = Node()\nfun test(): Unit = when (make()) { null -> {}; else -> error(\"stop\") }",
    ) {
        let [plan] = owned.nullable_whens() else {
            panic!("one nullable when");
        };
        let [normal, abort] = plan.entries() else {
            panic!("both entries analyzed");
        };
        assert!(normal.falls_through());
        assert!(!abort.falls_through() && !abort.breaks() && !abort.continues());
        let points: Vec<_> = owned
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Temporary(plan.descriptor().subject()))
            .map(|drop| drop.point())
            .collect();
        assert_eq!(
            points,
            [UnitDropPoint::AfterExpression(
                plan.descriptor().expression()
            )],
            "only the continuing path cleans the held subject"
        );
    }
}

#[test]
fn nested_control_preserves_valid_outer_subject_proof() {
    for (text, count) in [
        (
            "fun test(x: Boolean?): Boolean = when (x) { null -> false; else -> { val ignored = when (x) { true -> 0; false -> 1 }; return x } }",
            1,
        ),
        (
            "fun test(x: Int?, y: Int?): Int = when (x) { null -> 0; else -> { val ignored = when (y) { null -> 0; else -> y }; return x } }",
            2,
        ),
    ] {
        for rooted in [false, true] {
            use lang_frontend::type_checking::Copyability;
            let (sources, parsed, owned, _, typed) = nullable_unit::checked_with_evidence(
                text,
                "nullable-ownership.ko",
                rooted,
                standard_environments(),
            );
            let typed = typed.types();
            let proofs = typed.nullable_when_uses();
            assert_eq!(owned.nullable_whens().len(), count);
            assert_eq!(proofs.len(), 2);
            let outer_use = proofs
                .iter()
                .find(|proof| {
                    parsed
                        .ast()
                        .expressions()
                        .get(proof.reference().expression())
                        .is_ok_and(|node| {
                            node.span().start() == text.rfind("return x").unwrap() + "return ".len()
                        })
                })
                .expect("proof on the exact outer return operand");
            let inner_use = proofs.iter().find(|proof| *proof != outer_use).unwrap();
            for (proof, spelling) in [
                (outer_use, "x"),
                (inner_use, if count == 1 { "x" } else { "y" }),
            ] {
                let plan = owned
                    .nullable_when(proof.control())
                    .expect("actual nullable control plan");
                let descriptor = plan.descriptor();
                assert_eq!(
                    (proof.subject(), Some(proof.symbol())),
                    (descriptor.subject(), descriptor.stable_symbol())
                );
                assert_eq!(
                    (proof.entry_index(), proof.body()),
                    (1, descriptor.entries()[1].body())
                );
                let node = parsed
                    .ast()
                    .expressions()
                    .get(proof.reference().expression())
                    .unwrap();
                assert_eq!(sources.slice(node.span()), Ok(spelling));
                assert_eq!(
                    typed.expression_type(proof.expression()),
                    Some(proof.inner_type())
                );
                assert_eq!(typed.copyability(proof.inner_type()), Copyability::Copyable);
            }
            assert_eq!(inner_use.control() == outer_use.control(), count == 1);
            assert!(owned.loans().is_empty());
            assert!(owned.drops().is_empty());
            assert!(owned.deferred().is_empty());
            assert!(owned.validate().is_ok());
        }
    }
}

#[test]
fn unconsumed_temporary_subject_is_cleaned_on_the_normal_non_null_edge() {
    for owned in checked_nullable_unit(
        "class Node {}\nfun make(): Node? = Node()\nfun test(): Unit = when (make()) { null -> {}; else -> {} }",
    ) {
        let [plan] = owned.nullable_whens() else {
            panic!("one nullable when");
        };
        assert_eq!(plan.entries().len(), 2);
        let [null, non_null] = plan.descriptor().entries() else {
            panic!("both nullable domains");
        };
        assert_eq!(null.body_domain(), UnitNullableWhenDomain::Null);
        assert_eq!(non_null.body_domain(), UnitNullableWhenDomain::NonNull);
        assert!(plan.entries().iter().all(|entry| entry.falls_through()));
        let points: Vec<_> = owned
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Temporary(plan.descriptor().subject()))
            .map(|drop| drop.point())
            .collect();
        assert_eq!(
            points,
            [UnitDropPoint::AfterExpression(
                plan.descriptor().expression()
            )],
            "both normal paths share one cleanup of the evaluated subject"
        );
    }
}

#[test]
fn non_null_condition_value_delivery_is_recorded_before_selecting_body() {
    use lang_frontend::{
        ownership_checking::{UnitCallArgumentOwnershipKind, UnitValueDeliveryKind},
        parser::WhenCondition,
    };
    let text = "fun identity(own x: Boolean): Boolean = x\nfun test(x: Boolean?): Int = when (x) { null -> 0; identity(x) -> 1; else -> 2 }";
    for rooted in [false, true] {
        let (sources, parsed, owned, _, typed) = nullable_unit::checked_with_evidence(
            text,
            "nullable-ownership.ko",
            rooted,
            standard_environments(),
        );
        let typed = typed.types();
        let [copy] = owned.value_deliveries() else {
            panic!("one Value delivery: {:?}", owned.value_deliveries())
        };
        let [contract] = owned.call_argument_contracts() else {
            panic!("one original argument contract")
        };
        let [proof] = typed.non_null_uses() else {
            panic!("one exact refined use")
        };
        assert_eq!(copy.kind(), UnitValueDeliveryKind::Copy);
        assert_eq!(contract.kind(), UnitCallArgumentOwnershipKind::Value);
        assert_eq!(contract.parameter_index(), 0);
        assert_eq!(contract.parameter_type(), proof.narrowed_type());
        assert_eq!(
            (contract.call(), contract.argument()),
            (copy.call(), copy.argument())
        );
        assert_eq!(copy.argument(), proof.expression());
        let place = copy.place().unwrap();
        assert_eq!(place.root(), proof.symbol());
        assert!(place.fields().is_empty() && place.elements().is_empty());
        assert_eq!(sources.slice(copy.span()), Ok("x"));
        assert_eq!(sources.slice(contract.call_span()), Ok("identity(x)"));
        let (_, node) = parsed
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| matches!(node.payload(), Expression::When { .. }))
            .unwrap();
        let Expression::When { entries, .. } = node.payload() else {
            unreachable!()
        };
        let [WhenCondition::Expression(condition)] = entries[1].conditions.as_slice() else {
            panic!("the second entry has one condition");
        };
        assert_eq!(copy.call().expression(), *condition);
        assert!(owned.loans().is_empty());
        assert!(owned.deferred().is_empty());
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn aborting_nullable_branch_has_no_normal_outcome() {
    for owned in checked_nullable_unit(
        "fun test(x: Int?): Int = when (x) { null -> 0; else -> error(\"stop\") }",
    ) {
        let [plan] = owned.nullable_whens() else {
            panic!("one nullable when");
        };
        let [null, abort] = plan.entries() else {
            panic!("both source branches checked");
        };
        assert_eq!((null.index(), abort.index()), (0, 1));
        assert!(null.falls_through());
        assert!(!abort.falls_through() && !abort.breaks() && !abort.continues());
        let [null_descriptor, abort_descriptor] = plan.descriptor().entries() else {
            panic!("both typed branches");
        };
        assert_eq!(null.body(), null_descriptor.body());
        assert_eq!(abort.body(), abort_descriptor.body());
    }
}

#[test]
fn branch_summary_retains_partial_consumption_without_claiming_every_path_moves() {
    let text = include_str!("ownership_nullable_when/fixtures/partial-own-call.ko");
    partial_own_call::assert_partial_own_call(text);
}

#[test]
fn copyable_inner_copy_is_legal_while_subject_has_a_shared_loan() {
    let text = include_str!("ownership_nullable_when/fixtures/copy-while-shared.ko");
    copy_while_shared::assert_copy_while_shared(text);
}

#[test]
fn replacement_does_not_inherit_the_original_subject_extraction_proof() {
    let text = "fun test(input: Int?, replacement: Int?): Int? { var x = input; return (when (x) { null -> null; else -> { x = replacement; if (true) { x } else { x } } }) }";
    replacement_proof::assert_nullable_subject(text, true);
    let block = text.replace("x = replacement;", "block { x = replacement };");
    replacement_proof::assert_nullable_subject(&block, true);
    let no_write = text.replace("x = replacement; ", "");
    replacement_proof::assert_nullable_subject(&no_write, false);
}

#[test]
fn inner_value_delivery_copies_original_nullable_body_payload() {
    let text = include_str!("ownership_nullable_when/fixtures/copy-when-body.ko");
    copy_while_shared::assert_body_copy(text);
}

#[test]
fn inner_value_delivery_records_consume() {
    let text =
        "class Node {}\nfun test(own x: Node?): Node = when (x) { null -> Node(); else -> x }";
    retained_boundaries::assert_owned_nullable_payload_moves_root(text);
}

#[test]
fn named_nullable_read_borrows_without_extracting() {
    retained_boundaries::named_nullable_read_borrows_without_extracting();
}

#[test]
fn nullable_field_keeps_place_but_does_not_narrow_a_repeated_read() {
    let text = include_str!("ownership_nullable_when/fixtures/unstable-field.ko");
    projection_proof::assert_unit_projection(text, true);
}

#[test]
fn nullable_index_keeps_place_but_does_not_narrow_a_repeated_read() {
    let text = include_str!("ownership_nullable_when/fixtures/unstable-index.ko");
    projection_proof::assert_unit_projection(text, false);
}

#[test]
fn invalid_nullable_delivery_publishes_no_partial_plan() {
    for rooted in [false, true] {
        let checked = |text: &str| {
            nullable_unit::checked(
                text,
                "nullable-ownership.ko",
                rooted,
                standard_environments(),
            )
            .2
        };

        let owned = checked(
            "class Node {}\nfun bad(x: Node?): Node = when (x) { null -> Node(); else -> x }",
        );
        assert!(!owned.diagnostics().is_empty());
        assert!(owned.nullable_whens().is_empty());
        assert!(owned.drops().is_empty());
    }
}

#[test]
fn control_result_delivery_cannot_move_a_borrowed_owner() {
    for rooted in [false, true] {
        let checked = |text: &str| {
            nullable_unit::checked(
                text,
                "nullable-ownership.ko",
                rooted,
                standard_environments(),
            )
            .2
        };

        // If and when must apply the same Value contract to their result branches.
        for text in [
            "class Node {}\nfun extract(flag: Boolean, x: Node): Node = if (flag) { x } else { Node() }",
            "class Node {}\nfun extract(flag: Boolean, x: Node): Node = when (flag) { true -> x; false -> Node() }",
        ] {
            let owned = checked(text);
            let codes: Vec<_> = owned
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect();
            assert_eq!(codes, ["L0133"], "{text}");
        }
    }
}

#[test]
fn transferred_control_result_keeps_source_moved_after_join() {
    for rooted in [false, true] {
        let checked = |text: &str| {
            nullable_unit::checked(
                text,
                "nullable-ownership.ko",
                rooted,
                standard_environments(),
            )
            .2
        };

        let owned = checked(
            "class Node {}\nfun test(own x: Node?): Unit { val result = when (x) { null -> Node(); else -> x }; val reused = x }",
        );
        let codes: Vec<_> = owned
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(
            codes,
            ["L0131"],
            "result delivery must consume the original owner"
        );
        assert!(owned.drops().is_empty());
    }
}

#[test]
fn copyable_inner_preserves_borrow_and_inout_capabilities() {
    // A proof permits copying the inner value without acquiring the caller's owner.
    for (text, capability) in [
        (
            "fun extract(x: Int?): Int = when (x) { null -> 0; else -> x }",
            OwnershipBindingKind::Shared,
        ),
        (
            "fun extract(inout x: Int?): Int = when (x) { null -> 0; else -> x }",
            OwnershipBindingKind::Exclusive,
        ),
        (
            "value class Token(val item: Int)\nfun extract(x: Token?): Token = when (x) { null -> Token(0); else -> x }",
            OwnershipBindingKind::Shared,
        ),
        (
            "enum class Flag { On, Off }\nfun extract(x: Flag?): Flag = when (x) { null -> Flag.Off; else -> x }",
            OwnershipBindingKind::Shared,
        ),
    ] {
        for owned in checked_nullable_unit(text) {
            let [plan] = owned.nullable_whens() else {
                panic!("original nullable subject plan: {text}");
            };
            let root = plan.source_place().expect("named subject").root();
            assert_eq!(owned.binding_kind(root), Some(capability), "{text}");
            assert!(
                !owned
                    .drops()
                    .iter()
                    .any(|drop| drop.target() == UnitDropTarget::Named(root))
            );
            assert_eq!(plan.entries().len(), 2);
            assert!(plan.entries().iter().all(|entry| entry.falls_through()));
        }
    }
}

#[test]
fn owned_nullable_node_moves_the_original_root() {
    retained_boundaries::owned_nullable_node_moves_the_original_root();
}

#[test]
fn owned_move_only_inner_can_transfer_the_whole_root() {
    for text in [
        "class Node {}\nvalue class Wrapped(val node: Node)\nfun extract(own x: Wrapped?): Wrapped = when (x) { null -> Wrapped(Node()); else -> x }",
        "class Node {}\nenum class Event { Empty, Full(node: Node) }\nfun extract(own x: Event?): Event = when (x) { null -> Event.Empty; else -> x }",
        "fun extract(own x: String?): String = when (x) { null -> \"\"; else -> x }",
        "value class Token(val item: Int)\nfun extract(own x: Box<Token>?, own fallback: Box<Token>): Box<Token> = when (x) { null -> fallback; else -> x }",
        "fun extract(own x: Rc<Int>?, own fallback: Rc<Int>): Rc<Int> = when (x) { null -> fallback; else -> x }",
    ] {
        retained_boundaries::assert_owned_nullable_payload_moves_root(text);
    }
}

#[test]
fn proof_does_not_grant_move_permission_to_borrow_or_inout() {
    for rooted in [false, true] {
        let checked = |text: &str| {
            nullable_unit::checked(
                text,
                "nullable-ownership.ko",
                rooted,
                standard_environments(),
            )
            .2
        };

        for mode in ["", "inout "] {
            let text = format!(
                "class Node {{}}\nfun extract({mode}x: Node?): Node = when (x) {{ null -> Node(); else -> x }}"
            );
            let owned = checked(&text);
            let codes: Vec<_> = owned
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect();
            assert_eq!(codes, ["L0133"], "{text}");
            assert!(
                owned.drops().is_empty(),
                "invalid ownership must not publish drop plans"
            );
        }
    }
}

#[test]
fn repeated_field_and_element_reads_cannot_reuse_subject_proof_for_move() {
    for rooted in [false, true] {
        let checked = |text: &str| {
            nullable_unit::checked(
                text,
                "nullable-ownership.ko",
                rooted,
                standard_environments(),
            )
            .2
        };

        // Return nullable to avoid pretending the repeated read has the internal subject's proof.
        for (text, code) in [
            (
                "class Node {}\nclass Holder(val item: Node?)\nfun extract(own h: Holder): Node? = when (h.item) { null -> null; else -> h.item }",
                "L0132",
            ),
            (
                "class Node {}\nfun extract(own xs: List<Node?>): Node? = when (xs[0]) { null -> null; else -> xs[0] }",
                "L0136",
            ),
        ] {
            let owned = checked(text);
            let codes: Vec<_> = owned
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect();
            assert_eq!(codes, [code], "{text}");
        }
    }
}

#[test]
fn nullable_extraction_respects_active_loan_and_previous_move() {
    for rooted in [false, true] {
        let checked = |text: &str| {
            nullable_unit::checked(
                text,
                "nullable-ownership.ko",
                rooted,
                standard_environments(),
            )
            .2
        };

        for (text, code) in [
            (
                "class Node {}\nfun take(own x: Node): Unit {}\nfun outer(x: Node?, own result: Unit): Unit {}\nfun test(own x: Node?): Unit = outer(x, when (x) { null -> {}; else -> take(x) })",
                "L0135",
            ),
            (
                "class Node {}\nfun take(own x: Node): Unit {}\nfun test(own x: Node?): Unit = when (x) { null -> {}; else -> { val first = take(x); val second = take(x) } }",
                "L0131",
            ),
        ] {
            let owned = checked(text);
            let codes: Vec<_> = owned
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect();
            assert_eq!(codes, [code], "{text}");
            assert!(owned.drops().is_empty());
        }
    }
}

#[test]
fn read_only_when_does_not_consume_named_subject_needed_after_join() {
    for owned in checked_nullable_unit(
        "class Node {}\nfun read(x: Node?): Unit {}\nfun test(own x: Node?): Unit { val result = when (x) { null -> {}; else -> read(x) }; val later = read(x) }",
    ) {
        let [plan] = owned.nullable_whens() else {
            panic!("one nullable when");
        };
        let root = plan.source_place().expect("named subject").root();
        let mut reads = owned.loans().iter().filter(
            |loan| matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == root),
        );
        let inside = reads.next().expect("branch borrows the original subject");
        let later = reads
            .next()
            .expect("post-join read borrows the same subject");
        assert!(reads.next().is_none());
        assert!(inside.begin_span().start() < later.begin_span().start());
        assert_ne!(inside.call(), later.call());
        assert_eq!([inside.kind(), later.kind()], [LoanKind::Shared; 2]);
        let root_drops: Vec<_> = owned
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Named(root))
            .collect();
        assert_eq!(root_drops.len(), 1);
        assert_eq!(
            root_drops[0].point(),
            UnitDropPoint::CallReturn(later.call())
        );
    }
}

#[test]
fn earlier_comma_match_keeps_drop_obligation_skipped_by_later_move() {
    // Only probe owns the later edge. The null edge must still destroy the unused resource.
    for owned in checked_nullable_unit(
        "class Resource {}\nfun probe(own resource: Resource): Boolean = true\nfun test(flag: Boolean?, own resource: Resource): Int = when (flag) { null, probe(resource) -> 0; else -> 0 }",
    ) {
        let drops: Vec<_> = owned
            .drops()
            .iter()
            .filter(|fact| matches!(fact.target(), UnitDropTarget::Named(_)))
            .collect();
        assert_eq!(drops.len(), 2, "each callable owns one drop: {drops:?}");
        assert_ne!(drops[0].target(), drops[1].target());
        assert!(
            drops.iter().any(|drop| matches!(
                drop.point(),
                UnitDropPoint::WhenAlternativeMatch {
                    entry: 0,
                    alternative: 0,
                    ..
                }
            )),
            "early match retains the cleanup skipped by the later move: {drops:?}"
        );
    }
}
