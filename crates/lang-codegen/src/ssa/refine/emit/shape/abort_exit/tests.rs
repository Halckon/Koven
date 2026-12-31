use super::*;
use crate::ssa::{
    model::{LoanKind, Program, ScalarConstant, SsaTypeKind},
    refine::body::RStmt,
};
use lang_frontend::source::SourceMap;

fn types() -> (
    Program,
    crate::ssa::model::SsaTypeId,
    crate::ssa::model::SsaTypeId,
) {
    let mut program = Program::default();
    let id = program.add_module("abort-transport");
    let module = program.module_mut(id).unwrap();
    let string = module.intern_type(SsaTypeKind::StringOwner);
    let boolean = module.intern_type(SsaTypeKind::Boolean);
    (program, string, boolean)
}

fn span() -> Span {
    let mut sources = SourceMap::new();
    let id = sources.add_source("abort.ko", "abort").unwrap();
    sources.span(id, 0, 5).unwrap()
}

fn push(body: &mut RefinedBody, block: BlockRef, op: ROp, results: Vec<Slot>, span: Span) {
    body.blocks[block.0].statements.push(RStmt {
        loop_tag: None,
        fresh_loop_tag: None,
        loan_tag: None,
        op,
        results,
        span,
    });
}

#[test]
fn abort_extra_transport_replays_alias_retirement_and_redefinition() {
    let (_program, string, _) = types();
    let span = span();
    let mut body = RefinedBody::default();
    let block = body.block();
    let old = body.slot(EntityType::Value(string));
    let owner = body.slot(EntityType::Value(string));
    let distinct = body.slot(EntityType::Value(string));
    push(
        &mut body,
        block,
        ROp::Alias { source: old },
        vec![owner],
        span,
    );
    let empty = BTreeSet::new();
    let state = AbortExit::new(&body, block);
    assert_eq!(
        state.transport(
            [old, owner, distinct].into_iter(),
            &BTreeSet::from([owner]),
            &empty
        ),
        BTreeSet::from([owner, distinct])
    );
    // A normal successor still using the original slot must not receive a
    // second extra name of its actual owner.
    assert_eq!(
        state.transport([old, owner].into_iter(), &BTreeSet::from([old]), &empty),
        BTreeSet::from([old])
    );
    push(&mut body, block, ROp::Drop { owner }, vec![], span);
    let state = AbortExit::new(&body, block);
    assert_eq!(
        state.transport([old, owner, distinct].into_iter(), &empty, &empty),
        BTreeSet::from([distinct])
    );
    // Redefining the lexical slot creates a different physical generation;
    // neither its new value nor the unrelated incoming value is retired.
    push(
        &mut body,
        block,
        ROp::StringLiteral {
            string,
            bytes: b"new".to_vec(),
        },
        vec![owner],
        span,
    );
    let state = AbortExit::new(&body, block);
    assert_eq!(
        state.transport([old, owner, distinct].into_iter(), &empty, &empty),
        BTreeSet::from([owner, distinct])
    );
}

#[test]
fn abort_extra_transport_carries_only_the_actual_owner_backing_a_live_loan() {
    let (_program, string, _) = types();
    let span = span();
    let mut body = RefinedBody::default();
    let block = body.block();
    let owner = body.slot(EntityType::Value(string));
    let other = body.slot(EntityType::Value(string));
    let place = body.slot(EntityType::Place(string));
    let loan = body.slot(EntityType::Loan {
        kind: LoanKind::Shared,
        target: string,
    });
    for (slot, bytes) in [(owner, b"x"), (other, b"y")] {
        push(
            &mut body,
            block,
            ROp::StringLiteral {
                string,
                bytes: bytes.to_vec(),
            },
            vec![slot],
            span,
        );
    }
    push(
        &mut body,
        block,
        ROp::RootPlace { owner },
        vec![place],
        span,
    );
    push(
        &mut body,
        block,
        ROp::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        },
        vec![loan],
        span,
    );
    let empty = BTreeSet::new();
    let state = AbortExit::new(&body, block);
    assert_eq!(
        state.transport([loan].into_iter(), &empty, &empty),
        BTreeSet::from([owner, loan])
    );
    // Retargeting the actual place to a same-typed distinct owner cannot
    // accidentally retain the former backing owner or carry the place.
    body.blocks[block.0].statements[2].op = ROp::RootPlace { owner: other };
    let state = AbortExit::new(&body, block);
    assert_eq!(
        state.transport([loan].into_iter(), &empty, &empty),
        BTreeSet::from([other, loan])
    );
    push(&mut body, block, ROp::BorrowEnd { loan }, vec![], span);
    let state = AbortExit::new(&body, block);
    assert!(
        state
            .transport([loan].into_iter(), &empty, &empty)
            .is_empty()
    );
}

#[test]
fn actual_abort_shape_retains_original_literal_owner_across_both_arms_and_join() {
    let (_program, string, boolean) = types();
    let span = span();
    let mut body = RefinedBody::default();
    let entry = body.block();
    let yes = body.block();
    let no = body.block();
    let join = body.block();
    let owner = body.slot(EntityType::Value(string));
    let place = body.slot(EntityType::Place(string));
    let loan = body.slot(EntityType::Loan {
        kind: LoanKind::Shared,
        target: string,
    });
    let condition = body.slot(EntityType::Value(boolean));
    push(
        &mut body,
        entry,
        ROp::StringLiteral {
            string,
            bytes: b"x".to_vec(),
        },
        vec![owner],
        span,
    );
    push(
        &mut body,
        entry,
        ROp::RootPlace { owner },
        vec![place],
        span,
    );
    push(
        &mut body,
        entry,
        ROp::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        },
        vec![loan],
        span,
    );
    push(
        &mut body,
        entry,
        ROp::Constant(ScalarConstant::Boolean(true)),
        vec![condition],
        span,
    );
    body.blocks[entry.0].terminator = Some((
        RTerm::Branch {
            condition,
            when_true: yes,
            when_false: no,
        },
        span,
    ));
    body.blocks[yes.0].terminator = Some((RTerm::Goto(join), span));
    body.blocks[no.0].terminator = Some((RTerm::Goto(join), span));
    body.blocks[join.0].terminator = Some((RTerm::Abort(RAbort::Error { message: loan }), span));
    let actual = super::super::shape(&body, span).unwrap();
    for block in [yes, no, join] {
        assert_eq!(actual.live_in[&block], BTreeSet::from([owner, loan]));
    }
    assert!(actual.live_in[&entry].is_empty());
}

#[test]
fn long_alias_chain_is_one_current_generation_not_many_exit_columns() {
    let (_program, string, _) = types();
    let span = span();
    let mut body = RefinedBody::default();
    let block = body.block();
    let original = body.slot(EntityType::Value(string));
    let mut last = original;
    let mut all = vec![original];
    for _ in 0..128 {
        let next = body.slot(EntityType::Value(string));
        push(
            &mut body,
            block,
            ROp::Alias { source: last },
            vec![next],
            span,
        );
        all.push(next);
        last = next;
    }
    let state = AbortExit::new(&body, block);
    assert_eq!(state.current.len(), 129);
    assert_eq!(state.members.len(), 1);
    assert_eq!(state.members.values().next().unwrap().len(), 129);
    // Many distinct normal demands, none of which is an extra candidate.
    // The final alias is the only demanded name of the actual owner. Even
    // querying all 129 candidate names visits its 129-member group once.
    let mut wanted = BTreeSet::from([last]);
    for _ in 0..1024 {
        wanted.insert(body.slot(EntityType::Value(string)));
    }
    let mut visits = 0;
    let result = state.transport_inner(all.iter().copied(), &wanted, &BTreeSet::new(), || {
        visits += 1
    });
    assert_eq!(result, BTreeSet::from([last]));
    assert_eq!(visits, 129);
    assert_eq!(
        state.transport(all.into_iter(), &BTreeSet::new(), &BTreeSet::new()),
        BTreeSet::from([original])
    );
}

#[test]
fn actual_abort_join_keeps_common_incoming_owner_before_alias_deduplication() {
    let (_program, string, boolean) = types();
    let span = span();
    for alias_both in [false, true] {
        let mut body = RefinedBody::default();
        let entry = body.block();
        let yes = body.block();
        let no = body.block();
        let join = body.block();
        let owner = body.slot(EntityType::Value(string));
        let yes_name = body.slot(EntityType::Value(string));
        let no_name = body.slot(EntityType::Value(string));
        let condition = body.slot(EntityType::Value(boolean));
        push(
            &mut body,
            entry,
            ROp::StringLiteral {
                string,
                bytes: b"x".to_vec(),
            },
            vec![owner],
            span,
        );
        push(
            &mut body,
            entry,
            ROp::Constant(ScalarConstant::Boolean(true)),
            vec![condition],
            span,
        );
        push(
            &mut body,
            yes,
            ROp::Alias { source: owner },
            vec![yes_name],
            span,
        );
        if alias_both {
            push(
                &mut body,
                no,
                ROp::Alias { source: owner },
                vec![no_name],
                span,
            );
        }
        body.blocks[entry.0].terminator = Some((
            RTerm::Branch {
                condition,
                when_true: yes,
                when_false: no,
            },
            span,
        ));
        body.blocks[yes.0].terminator = Some((RTerm::Goto(join), span));
        body.blocks[no.0].terminator = Some((RTerm::Goto(join), span));
        body.blocks[join.0].terminator = Some((RTerm::Abort(RAbort::NullAssertion), span));
        let actual = super::super::shape(&body, span).unwrap();
        for block in [yes, no, join] {
            assert_eq!(actual.live_in[&block], BTreeSet::from([owner]));
        }
        assert!(actual.live_in[&entry].is_empty());
    }
}

#[test]
fn common_transport_deduplicates_only_names_equal_on_every_actual_predecessor() {
    let (_program, string, _) = types();
    let span = span();
    let mut body = RefinedBody::default();
    let left = body.block();
    let right = body.block();
    let a = body.slot(EntityType::Value(string));
    let b = body.slot(EntityType::Value(string));
    let c = body.slot(EntityType::Value(string));
    push(&mut body, left, ROp::Alias { source: a }, vec![b], span);
    push(&mut body, right, ROp::Alias { source: a }, vec![b], span);

    let empty = BTreeSet::new();
    let left_exit = AbortExit::new(&body, left);
    let right_exit = AbortExit::new(&body, right);
    let mut common = CommonAbortTransport::default();
    for exit in [&left_exit, &right_exit] {
        common.intersect(exit, [a, c].into_iter(), &empty);
    }
    assert_eq!(common.finish(&BTreeSet::from([b])), BTreeSet::from([c]));

    // The same unused Alias destination can denote different owners on
    // different incoming edges. It is not a common original candidate and
    // adding it alongside the distinct owners would duplicate one transfer.
    body.blocks[right.0].statements[0].op = ROp::Alias { source: c };
    let right_exit = AbortExit::new(&body, right);
    let mut common = CommonAbortTransport::default();
    for exit in [&left_exit, &right_exit] {
        common.intersect(exit, [a, c].into_iter(), &empty);
    }
    assert_eq!(common.finish(&empty), BTreeSet::from([a, c]));
    let mut common = CommonAbortTransport::default();
    for exit in [&left_exit, &right_exit] {
        common.intersect(exit, [a, b, c].into_iter(), &empty);
    }
    // If an actual candidate roster is itself ambiguous, b cannot be used
    // as a cross-edge owner match. Ordinary verification remains authoritative.
    let selected = common.finish(&empty);
    for exit in [&left_exit, &right_exit] {
        assert_eq!(
            selected
                .iter()
                .map(|&slot| exit.generation(slot))
                .collect::<BTreeSet<_>>()
                .len(),
            selected.len()
        );
    }
}

#[test]
fn actual_abort_join_keeps_two_original_owners_not_conflicting_optional_alias() {
    let (_program, string, boolean) = types();
    let span = span();
    let mut body = RefinedBody::default();
    let entry = body.block();
    let yes = body.block();
    let no = body.block();
    let join = body.block();
    let a = body.slot(EntityType::Value(string));
    let c = body.slot(EntityType::Value(string));
    let b = body.slot(EntityType::Value(string));
    let condition = body.slot(EntityType::Value(boolean));
    let equal_yes = body.slot(EntityType::Value(boolean));
    let equal_no = body.slot(EntityType::Value(boolean));
    for (owner, bytes) in [(a, b"x"), (c, b"y")] {
        push(
            &mut body,
            entry,
            ROp::StringLiteral {
                string,
                bytes: bytes.to_vec(),
            },
            vec![owner],
            span,
        );
    }
    push(
        &mut body,
        entry,
        ROp::Constant(ScalarConstant::Boolean(true)),
        vec![condition],
        span,
    );
    for (block, source, result) in [(yes, a, equal_yes), (no, c, equal_no)] {
        push(&mut body, block, ROp::Alias { source }, vec![b], span);
        // Both original owners are genuine upward-exposed operands on both
        // arms. b is a physical alias, not a third owner or demanded input.
        push(
            &mut body,
            block,
            ROp::StringEqual { left: a, right: c },
            vec![result],
            span,
        );
        body.blocks[block.0].terminator = Some((RTerm::Goto(join), span));
    }
    body.blocks[entry.0].terminator = Some((
        RTerm::Branch {
            condition,
            when_true: yes,
            when_false: no,
        },
        span,
    ));
    body.blocks[join.0].terminator = Some((RTerm::Abort(RAbort::NullAssertion), span));
    let actual = super::super::shape(&body, span).unwrap();
    for block in [yes, no, join] {
        assert_eq!(actual.live_in[&block], BTreeSet::from([a, c]));
    }
    for block in [yes, no] {
        let exit = AbortExit::new(&body, block);
        assert_eq!(
            actual.live_in[&join]
                .iter()
                .map(|&slot| exit.generation(slot))
                .collect::<BTreeSet<_>>()
                .len(),
            2
        );
    }
    assert!(actual.live_in[&entry].is_empty());
}

#[test]
fn actual_preserved_intermediate_abort_edge_retains_common_original_name() {
    let (mut program, string, boolean) = types();
    let span = span();
    let mut body = RefinedBody::default();
    let entry = body.block();
    let yes = body.block();
    let yes_mid = body.block();
    let no = body.block();
    let join = body.block();
    body.blocks[yes_mid.0].preserve_header = true;
    let owner = body.slot(EntityType::Value(string));
    let branch_alias = body.slot(EntityType::Value(string));
    let condition = body.slot(EntityType::Value(boolean));
    push(
        &mut body,
        entry,
        ROp::StringLiteral {
            string,
            bytes: b"x".to_vec(),
        },
        vec![owner],
        span,
    );
    push(
        &mut body,
        entry,
        ROp::Constant(ScalarConstant::Boolean(true)),
        vec![condition],
        span,
    );
    push(
        &mut body,
        yes,
        ROp::Alias { source: owner },
        vec![branch_alias],
        span,
    );
    body.blocks[entry.0].terminator = Some((
        RTerm::Branch {
            condition,
            when_true: yes,
            when_false: no,
        },
        span,
    ));
    body.blocks[yes.0].terminator = Some((RTerm::Goto(yes_mid), span));
    body.blocks[yes_mid.0].terminator = Some((RTerm::Goto(join), span));
    body.blocks[no.0].terminator = Some((RTerm::Goto(join), span));
    body.blocks[join.0].terminator = Some((RTerm::Abort(RAbort::NullAssertion), span));
    let actual = super::super::shape(&body, span).unwrap();
    for block in [yes, yes_mid, no, join] {
        assert_eq!(actual.live_in[&block], BTreeSet::from([owner]));
    }
    assert!(actual.live_in[&entry].is_empty());

    // Run the actual block emitter, including its normal straight-line
    // folding policy and the preserved middle edge. No synthetic SSA
    // repair: ordinary verification must accept the emitted transfer.
    let module = program.module_mut(string.module()).unwrap();
    let function_id = module
        .add_function("abort-transport", Vec::new(), Origin::Source(span))
        .unwrap();
    let function = module.function_mut(function_id).unwrap();
    let physical_entry = function
        .add_block(Vec::new(), Origin::Source(span))
        .unwrap();
    super::super::super::emit(&body, function, physical_entry, &[], span).unwrap();
    assert_eq!(function.blocks.len(), 5);
    assert!(
        function
            .blocks
            .iter()
            .skip(1)
            .all(|block| block.parameters.len() == 1)
    );
    crate::ssa::verify::verify_program(&program).unwrap();
}

/// 借用存活时，它借自的所有者必定还没被消费，不论所有者由哪个块、哪种操作形成；
/// 借用已归还或所有者已移走，就不得再搬运。
#[test]
fn held_loan_carries_its_owner_whatever_formed_it() {
    let (_program, string, _) = types();
    let span = span();
    let shared = EntityType::Loan {
        kind: LoanKind::Shared,
        target: string,
    };
    let empty = BTreeSet::new();
    for formed_here in [true, false] {
        let mut body = RefinedBody::default();
        let block = body.block();
        let [left, owner, moved] = [(); 3].map(|()| body.slot(EntityType::Value(string)));
        let [heap, field] = [(); 2].map(|()| body.slot(EntityType::Place(string)));
        let loan = body.slot(shared);
        if formed_here {
            push(
                &mut body,
                block,
                ROp::StringConcat { left, right: left },
                vec![owner],
                span,
            );
        }
        push(
            &mut body,
            block,
            ROp::HeapPayloadPlace { owner },
            vec![heap],
            span,
        );
        push(
            &mut body,
            block,
            ROp::FieldPlace {
                base: heap,
                field: 0,
            },
            vec![field],
            span,
        );
        push(
            &mut body,
            block,
            ROp::BorrowBegin {
                place: field,
                kind: LoanKind::Shared,
            },
            vec![loan],
            span,
        );
        let held = AbortExit::new(&body, block);
        assert_eq!(
            held.transport([loan].into_iter(), &empty, &empty),
            BTreeSet::from([owner, loan])
        );
        push(&mut body, block, ROp::BorrowEnd { loan }, vec![], span);
        push(
            &mut body,
            block,
            ROp::StringAppend {
                owner,
                fragment: left,
            },
            vec![moved],
            span,
        );
        let ended = AbortExit::new(&body, block);
        assert!(
            ended
                .transport([loan, owner].into_iter(), &empty, &empty)
                .is_empty()
        );
    }
}
