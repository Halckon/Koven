//! Independently authenticate the actual emitted two-level owner transport.
use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::{incoming, parameter},
    model::{
        BlockId, EntityId, EntityType, Function, LoanKind, Operation, Origin, PlaceAccess, Program,
        SsaTypeKind, TerminatorKind,
    },
    refine_subset_tests::from_same_producer,
};
use lang_frontend::source::Span;
use std::collections::{BTreeMap, BTreeSet};

fn linear(function: &Function, start: BlockId, end: BlockId) -> Option<Vec<BlockId>> {
    let mut result = Vec::new();
    let mut at = start;
    loop {
        if result.contains(&at) {
            return None;
        }
        result.push(at);
        if at == end {
            return Some(result);
        }
        let TerminatorKind::Branch(edge) = &function.block(at)?.terminator.as_ref()?.kind else {
            return None;
        };
        if incoming(function, edge.target).len() != 1 {
            return None;
        }
        at = edge.target;
    }
}

// Unlike the singleton root check, stop at an authenticated inner join
// parameter. All incoming paths from the actual present edge must reach it.
fn from_join(function: &Function, actual: EntityId, expected: EntityId) -> bool {
    let mut pending = vec![actual];
    let mut seen = BTreeSet::new();
    let mut reached = false;
    while let Some(entity) = pending.pop() {
        if entity == expected {
            reached = true;
            continue;
        }
        if !seen.insert(entity) {
            return false;
        }
        let Some((block, index)) = parameter(function, entity) else {
            return false;
        };
        let preds = incoming(function, block);
        if preds.is_empty() {
            return false;
        }
        for (_, edge) in preds {
            let Some(value) = edge.arguments.get(index) else {
                return false;
            };
            if function.entity(*value).map(|row| row.ty)
                != function.entity(expected).map(|row| row.ty)
            {
                return false;
            }
            pending.push(*value);
        }
    }
    reached
}

pub(super) fn verify(
    program: &Program,
    completed: &BTreeMap<&'static str, BTreeSet<(String, usize, usize)>>,
    worker: Span,
    sink: Span,
    [null_span, bool_span, arg_span, call_span, output_span]: [Span; 5],
) {
    let [f] = program
        .modules
        .iter()
        .flat_map(|m| m.functions.iter())
        .filter(|function| function.origin == Origin::Source(worker))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual source worker")
    };
    let [actual_sink] = program
        .modules
        .iter()
        .flat_map(|m| m.functions.iter())
        .filter(|function| function.origin == Origin::Source(sink))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual source sink")
    };
    let key = (f.name.clone(), worker.start(), worker.end());
    assert_eq!(
        completed
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect::<Vec<_>>(),
        ["refine"]
    );
    let module = program.module(f.id.module()).unwrap();
    let entry = f.block(f.entry_block().unwrap()).unwrap();
    let [original @ EntityId::Value(_), flag @ EntityId::Loan(_)] = entry.parameters.as_slice()
    else {
        panic!("actual own nullable and shared Bool formals")
    };
    let EntityType::Value(nullable) = f.entity(*original).unwrap().ty else {
        panic!()
    };
    let Some(SsaTypeKind::NullableHandle { inner }) = module.type_kind(nullable) else {
        panic!("nullable handle representation")
    };
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    } = f.entity(*flag).unwrap().ty
    else {
        panic!("actual shared Bool")
    };
    assert_eq!(module.type_kind(target), Some(&SsaTypeKind::Boolean));
    let same = |actual, expected| from_same_producer(f, actual, expected);
    let [outer] = f
        .blocks
        .iter()
        .filter_map(|block| block.terminator.as_ref())
        .filter(|term| {
            term.origin == Origin::Source(null_span)
                && matches!(term.kind, TerminatorKind::NullableBranch { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual positive nullable guard")
    };
    let TerminatorKind::NullableBranch {
        owner,
        when_null,
        when_non_null,
        view,
    } = &outer.kind
    else {
        unreachable!()
    };
    assert!(same(EntityId::Value(*owner), *original));
    // The NullableBranch creates its view as the successor's LAST
    // parameter, not as an ordinary transported edge argument. Authenticate
    // that exact definition then stop the lineage proof there.
    let generated_view = EntityId::Loan(*view);
    let non_null = f.block(when_non_null.target).unwrap();
    assert_eq!(non_null.parameters.last(), Some(&generated_view));
    assert_eq!(non_null.parameters.len(), when_non_null.arguments.len() + 1);
    assert!(!when_non_null.arguments.contains(&generated_view));
    assert_eq!(
        parameter(f, generated_view),
        Some((non_null.id, non_null.parameters.len() - 1))
    );
    assert_eq!(
        f.entity(generated_view).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            target: *inner
        }
    );
    let [bool_read] = f
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(bool_span)
                && matches!(row.operation, Operation::Read { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual typed Bool read")
    };
    let Operation::Read {
        source: PlaceAccess::Loan(loan),
    } = bool_read.operation
    else {
        panic!()
    };
    assert!(same(EntityId::Loan(loan), *flag));
    let [condition @ EntityId::Value(_)] = bool_read.results.as_slice() else {
        panic!()
    };
    let [inner_branch]=f.blocks.iter().filter_map(|block|block.terminator.as_ref().map(|term|(block,term))).filter(|(_,term)|matches!(term.kind,TerminatorKind::Conditional{condition:actual,..} if same(EntityId::Value(actual),*condition))).collect::<Vec<_>>()[..] else{panic!("actual inner condition")};
    assert!(linear(f, when_non_null.target, inner_branch.0.id).is_some());
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &inner_branch.1.kind
    else {
        unreachable!()
    };
    let [take] = f
        .instructions
        .iter()
        .filter(|row| matches!(row.operation, Operation::NullableTake { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique real NullableTake")
    };
    assert_eq!(take.origin, Origin::Source(arg_span));
    let Operation::NullableTake {
        owner: actual_owner,
        proof,
    } = take.operation
    else {
        unreachable!()
    };
    assert!(same(EntityId::Value(actual_owner), *original));
    assert!(from_join(f, EntityId::Loan(proof), generated_view));
    let [payload @ EntityId::Value(_)] = take.results.as_slice() else {
        panic!()
    };
    assert_eq!(f.entity(*payload).unwrap().ty, EntityType::Value(*inner));
    let [call] = f
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(call_span)
                && matches!(row.operation, Operation::DirectCall { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual sink call")
    };
    let Operation::DirectCall {
        callee,
        receiver: None,
        arguments,
    } = &call.operation
    else {
        panic!("direct owning sink")
    };
    assert_eq!(*callee, actual_sink.id);
    let [delivered] = arguments.as_slice() else {
        panic!()
    };
    assert!(same(*delivered, *payload));
    let [null] = f
        .instructions
        .iter()
        .filter(|row| matches!(row.operation,Operation::NullableNull{nullable:ty} if ty==nullable))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one real null carrier on consumed branch")
    };
    let [absent @ EntityId::Value(_)] = null.results.as_slice() else {
        panic!()
    };
    assert!(!f.instructions.iter().any(
        |row| matches!(row.operation,Operation::NullableWrap{nullable:ty,..} if ty==nullable)
    ));
    let [print] = f
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(output_span)
                && matches!(row.operation, Operation::PrintString { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual literal output")
    };
    let [drop]=f.instructions.iter().filter(|row|matches!(row.operation,Operation::Drop{owner} if f.entity(EntityId::Value(owner)).unwrap().ty==EntityType::Value(nullable))).collect::<Vec<_>>()[..] else{panic!("unique final nullable carrier drop")};
    let Operation::Drop { owner: carrier } = drop.operation else {
        unreachable!()
    };
    let final_carrier = EntityId::Value(carrier);
    let (outer_join, outer_slot) = parameter(f, final_carrier).expect("actual final join column");
    assert_eq!(outer_join, drop.block);
    let outer_preds = incoming(f, outer_join);
    assert_eq!(outer_preds.len(), 2);
    let [(null_pred, null_edge)] = outer_preds
        .iter()
        .copied()
        .filter(|(pred, _)| linear(f, when_null.target, *pred).is_some())
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact outer null predecessor")
    };
    assert!(same(null_edge.arguments[outer_slot], *original));
    let [(present_pred, present_edge)] = outer_preds
        .iter()
        .copied()
        .filter(|(pred, _)| *pred != null_pred)
        .collect::<Vec<_>>()[..]
    else {
        panic!()
    };
    // Find the actual inner join by its predecessors and exact nullable column.
    let mut inner_joins = Vec::new();
    for block in &f.blocks {
        let preds = incoming(f, block.id);
        if preds.len() != 2 {
            continue;
        }
        let [consumed] = preds
            .iter()
            .copied()
            .filter(|(pred, _)| linear(f, when_true.target, *pred).is_some())
            .collect::<Vec<_>>()[..]
        else {
            continue;
        };
        let [retained] = preds
            .iter()
            .copied()
            .filter(|(pred, _)| linear(f, when_false.target, *pred).is_some())
            .collect::<Vec<_>>()[..]
        else {
            continue;
        };
        if consumed.0 == retained.0 {
            continue;
        }
        for (column, param) in block.parameters.iter().copied().enumerate() {
            if f.entity(param).unwrap().ty == EntityType::Value(nullable)
                && same(consumed.1.arguments[column], *absent)
                && same(retained.1.arguments[column], *original)
            {
                inner_joins.push((block.id, param, consumed.0, retained.0));
            }
        }
    }
    let [(inner_join, inner_carrier, consumed_pred, retained_pred)] = inner_joins.as_slice() else {
        panic!("one exact inner consumed-null / retained-owner column")
    };
    assert_ne!(*inner_join, outer_join);
    assert!(from_join(
        f,
        present_edge.arguments[outer_slot],
        *inner_carrier
    ));
    let consumed_path = linear(f, when_true.target, *consumed_pred).unwrap();
    let consumed_ops = consumed_path
        .iter()
        .flat_map(|id| f.block(*id).unwrap().instructions.iter().copied())
        .collect::<Vec<_>>();
    let take_pos = consumed_ops.iter().position(|id| *id == take.id).unwrap();
    let call_pos = consumed_ops.iter().position(|id| *id == call.id).unwrap();
    let null_pos = consumed_ops.iter().position(|id| *id == null.id).unwrap();
    assert!(take_pos < call_pos && call_pos < null_pos);
    let retained_path = linear(f, when_false.target, *retained_pred).unwrap();
    assert_eq!(retained_path.iter().flat_map(|id|f.block(*id).unwrap().instructions.iter().map(|id|f.instruction(*id).unwrap())).filter(|row|matches!(row.operation,Operation::BorrowEnd{loan} if from_join(f,EntityId::Loan(loan),generated_view))).count(),1);
    let output_path = linear(f, *inner_join, present_pred).unwrap();
    assert!(output_path.contains(&print.block));
    assert!(!output_path.contains(&drop.block));
    assert!(
        matches!(f.block(drop.block).unwrap().terminator.as_ref().unwrap().kind,TerminatorKind::Return{ref values} if values.is_empty())
    );
    println!(
        "SPEC-1408 actual f={:?} inner={inner_join:?}/{inner_carrier:?} outer={outer_join:?}/{final_carrier:?} sinks={:?} output={:?} lexical-drop={:?}",
        f.id, take.id, print.id, drop.id
    );
}
