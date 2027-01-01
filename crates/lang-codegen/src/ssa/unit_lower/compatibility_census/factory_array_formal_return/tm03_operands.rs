//! Exact operand identities for the ordinary TM03 provider edge census.

use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::{
        incoming, instructions, parameter, result,
    },
    model::{
        BinaryOperator, BlockId, ComparisonOperator, Edge, EntityId, Function, Instruction,
        InstructionId, LoanKind, Operation, Origin, PlaceAccess, ScalarConstant,
    },
    refine_subset_tests::from_same_producer,
};
use lang_frontend::source::Span;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
pub(super) struct Guard {
    pub(super) span: Span,
    pub(super) left: Span,
    pub(super) right: Span,
    pub(super) kind: GuardKind,
}

#[derive(Clone, Copy)]
pub(super) enum GuardKind {
    Mode(i128),
    Long,
    Float,
    String,
    Resource,
}

// The loop cursor is a recurrence, not a single acyclic producer. Stop at the
// actual header column; neither a different column nor an ungrounded cycle
// can replace the cursor, even if all types happen to be the same.
pub(super) fn transported(f: &Function, actual: EntityId, anchor: EntityId) -> bool {
    fn walk(
        f: &Function,
        entity: EntityId,
        anchor: EntityId,
        active: &mut BTreeSet<EntityId>,
        done: &mut BTreeMap<EntityId, bool>,
    ) -> bool {
        if entity == anchor {
            return true;
        }
        if let Some(&known) = done.get(&entity) {
            return known;
        }
        if !active.insert(entity) {
            return false;
        }
        let found = parameter(f, entity).is_some_and(|(block, slot)| {
            let predecessors = incoming(f, block);
            !predecessors.is_empty()
                && predecessors.iter().all(|(_, edge)| {
                    let input = edge.arguments[slot];
                    f.entity(input).unwrap().ty == f.entity(entity).unwrap().ty
                        && walk(f, input, anchor, active, done)
                })
        });
        active.remove(&entity);
        done.insert(entity, found);
        found
    }
    walk(
        f,
        actual,
        anchor,
        &mut BTreeSet::new(),
        &mut BTreeMap::new(),
    )
}

fn producer(f: &Function, entity: EntityId) -> Option<&Instruction> {
    if let Some(inst) = result(f, entity) {
        return Some(inst);
    }
    let mut rows = f.instructions.iter().filter(|inst| {
        inst.results
            .iter()
            .any(|&seed| from_same_producer(f, entity, seed))
    });
    let row = rows.next()?;
    assert!(rows.next().is_none(), "one true physical producer");
    Some(row)
}

fn constant(f: &Function, entity: EntityId, value: ScalarConstant, origin: Option<Span>) -> bool {
    producer(f, entity).is_some_and(|inst| {
        inst.operation == Operation::Constant(value)
            && origin.is_none_or(|span| inst.origin == Origin::Source(span))
    })
}

fn shared_from(f: &Function, mut entity: EntityId, root: EntityId) -> bool {
    let mut seen = BTreeSet::new();
    while seen.insert(entity) {
        if from_same_producer(f, entity, root) {
            return true;
        }
        let Some(inst) = producer(f, entity) else {
            return false;
        };
        match inst.operation {
            Operation::SharedReborrow { source } => entity = EntityId::Loan(source),
            _ => return false,
        }
    }
    false
}

fn borrowed_owner(f: &Function, mut loan: EntityId) -> Option<EntityId> {
    let mut seen = BTreeSet::new();
    while seen.insert(loan) {
        match producer(f, loan)?.operation {
            Operation::SharedReborrow { source } => loan = EntityId::Loan(source),
            Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } => {
                let Operation::RootPlace { owner } = producer(f, EntityId::Place(place))?.operation
                else {
                    return None;
                };
                return Some(EntityId::Value(owner));
            }
            _ => return None,
        }
    }
    None
}

pub(super) fn assert_mode_argument(f: &Function, call: &Instruction, value: i128, span: Span) {
    let Operation::DirectCall {
        receiver: None,
        arguments,
        ..
    } = &call.operation
    else {
        panic!("actual authored ordinary mode call");
    };
    let [arg @ EntityId::Loan(_)] = arguments.as_slice() else {
        panic!("one actual Borrow mode argument");
    };
    let owner = borrowed_owner(f, *arg).expect("actual temporary mode owner");
    assert!(
        constant(f, owner, ScalarConstant::Integer(value), Some(span)),
        "actual mode argument must borrow its own authored literal"
    );
}

fn read_from(f: &Function, value: EntityId, root: EntityId) -> bool {
    producer(f, value).is_some_and(|inst| {
        matches!(inst.operation, Operation::Read { source: PlaceAccess::Loan(loan) }
            if shared_from(f, EntityId::Loan(loan), root))
    })
}

fn resource_n(f: &Function, value: EntityId, element: EntityId, span: Span) -> bool {
    let Some(read) = producer(f, value) else {
        return false;
    };
    if read.origin != Origin::Source(span) {
        return false;
    }
    // A Copyable field read from an intact Borrow parent uses HeapFieldRead
    // directly. A split-field read may instead consume a shared child loan.
    // Both must resolve the authored R.n (field 0) on this round's element.
    match read.operation {
        Operation::HeapFieldRead { receiver, field: 0 } => {
            shared_from(f, EntityId::Loan(receiver), element)
        }
        Operation::Read {
            source: PlaceAccess::Loan(child),
        } => producer(f, EntityId::Loan(child)).is_some_and(|field| {
            field.origin == Origin::Source(span)
                && matches!(field.operation, Operation::SharedHeapFieldLoan { base, field: 0 }
                    if shared_from(f, EntityId::Loan(base), element))
        }),
        _ => false,
    }
}

fn string_literal_owner(f: &Function, entity: EntityId, span: Span) -> Option<EntityId> {
    let owner = match entity {
        EntityId::Value(_) => Some(entity),
        EntityId::Loan(_) => borrowed_owner(f, entity),
        _ => None,
    }?;
    producer(f, owner).is_some_and(|inst| {
        inst.origin == Origin::Source(span)
            && matches!(&inst.operation, Operation::StringLiteral { bytes, .. } if bytes == b"skip")
    }).then_some(owner)
}

pub(super) fn assert_guard(
    f: &Function,
    comparison: &Instruction,
    guard: Guard,
    mode: EntityId,
    element: EntityId,
) {
    assert_eq!(comparison.origin, Origin::Source(guard.span));
    if matches!(guard.kind, GuardKind::String) {
        let Operation::StringEqual { left, right } = comparison.operation else {
            panic!("authored String equality must not be replaced or inverted");
        };
        let literal = if shared_from(f, left, element) {
            string_literal_owner(f, right, guard.right)
        } else if shared_from(f, right, element) {
            string_literal_owner(f, left, guard.right)
        } else {
            None
        }
        .expect("String equality must compare the actual borrowed element with its own literal");
        let mut drops = f.instructions.iter().filter(|inst| {
            matches!(inst.operation, Operation::Drop { owner }
                if from_same_producer(f, EntityId::Value(owner), literal))
        });
        let drop = drops
            .next()
            .expect("actual equality literal owner is retired");
        assert!(drops.next().is_none(), "one actual equality literal drop");
        assert_eq!(drop.block, comparison.block);
        let rows = instructions(f, comparison.block).expect("actual equality guard block");
        let position = |id| rows.iter().position(|inst| inst.id == id).unwrap();
        assert!(
            position(comparison.id) < position(drop.id),
            "the same literal owner retires after equality and before the actual guard edge"
        );
        return;
    }
    let Operation::Compare {
        operator: ComparisonOperator::Equal,
        left,
        right,
    } = comparison.operation
    else {
        panic!("authored scalar equality must not be replaced or inverted");
    };
    let left = EntityId::Value(left);
    let right = EntityId::Value(right);
    let literal = match guard.kind {
        GuardKind::Mode(value) => ScalarConstant::Integer(value),
        GuardKind::Long | GuardKind::Resource => ScalarConstant::Integer(7),
        GuardKind::Float => ScalarConstant::Float32(7.0f32.to_bits()),
        GuardKind::String => unreachable!("handled above"),
    };
    let operand = |value| match guard.kind {
        GuardKind::Mode(_) => read_from(f, value, mode),
        GuardKind::Long | GuardKind::Float => read_from(f, value, element),
        GuardKind::Resource => resource_n(f, value, element, guard.left),
        GuardKind::String => unreachable!("handled above"),
    };
    assert!(
        operand(left) && constant(f, right, literal.clone(), Some(guard.right))
            || operand(right) && constant(f, left, literal, Some(guard.right)),
        "authored equality requires the actual borrowed operand and exact literal"
    );
}

pub(super) fn cursor_step(
    f: &Function,
    edge: &Edge,
    cursor: EntityId,
    slot: usize,
) -> InstructionId {
    let delivered = edge.arguments[slot];
    let step = producer(f, delivered).expect("actual next cursor producer");
    let Operation::Binary {
        operator: BinaryOperator::Add,
        left,
        right,
    } = step.operation
    else {
        panic!("actual cursor step is Add");
    };
    assert!(
        transported(f, EntityId::Value(left), cursor),
        "cursor step must advance this header cursor"
    );
    assert!(
        constant(f, EntityId::Value(right), ScalarConstant::Integer(1), None),
        "actual cursor step advances exactly one"
    );
    step.id
}

pub(super) fn assert_header_inputs(
    f: &Function,
    header: BlockId,
    slot: usize,
    roots: [EntityId; 2],
    mut backedges: BTreeSet<BlockId>,
) {
    let mut seed = None;
    for (predecessor, edge) in incoming(f, header) {
        for root in roots {
            assert!(
                edge.arguments
                    .iter()
                    .any(|&arg| from_same_producer(f, arg, root)),
                "each incoming edge carries the actual provider owner and source"
            );
        }
        if backedges.remove(&predecessor) {
            continue;
        }
        assert!(
            seed.replace(edge.arguments[slot]).is_none(),
            "one actual initial cursor edge"
        );
    }
    assert!(
        backedges.is_empty(),
        "every checked backedge enters the actual cursor header"
    );
    let seed = seed.expect("initial cursor arrives through the actual header edge");
    assert!(
        constant(f, seed, ScalarConstant::Integer(0), None),
        "actual initial cursor is zero"
    );
}
