//! Actual origin, SSA producer and branch-order proof for the three provider exits.
use crate::ssa::{
    model::{
        Block, ComparisonOperator, EntityId, Function, Instruction, LoanKind, Operation, Origin,
        Program, ScalarConstant, TerminatorKind,
    },
    refine_subset_tests::from_same_producer,
};
use lang_frontend::source::{SourceMap, Span};

pub(super) struct Sites {
    pub lines: Span,
    pub lines_decl: Span,
    pub loop_at: Span,
    pub guard_at: Span,
    pub trim: Span,
    pub trim_decl: Span,
    pub starts: Span,
    pub starts_decl: Span,
    pub starts_receiver: Span,
    pub starts_colon: Span,
    pub initial: Span,
    pub initial_decl: Span,
    pub value: Span,
    pub value_decl: Span,
    pub early: Span,
    pub late: Span,
    pub exhausted: Span,
}

fn one<'a>(mut rows: impl Iterator<Item = &'a Instruction>) -> &'a Instruction {
    let row = rows.next().expect("one actual instruction");
    assert!(rows.next().is_none());
    row
}
fn result(row: &Instruction) -> EntityId {
    let [entity] = row.results.as_slice() else {
        panic!("one actual instruction result")
    };
    *entity
}
fn rows<'a>(function: &'a Function, block: &Block) -> std::vec::IntoIter<&'a Instruction> {
    block
        .instructions
        .iter()
        .map(|&id| function.instruction(id).unwrap())
        .collect::<Vec<_>>()
        .into_iter()
}
fn before(block: &Block, instructions: &[&Instruction]) {
    let positions = instructions
        .iter()
        .map(|row| {
            assert_eq!(row.block, block.id);
            block
                .instructions
                .iter()
                .position(|&id| id == row.id)
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert!(
        positions.windows(2).all(|w| w[0] < w[1]),
        "actual instruction path {positions:?}"
    );
}
fn returned(function: &Function, span: Span) -> &Block {
    let [block] = function
        .blocks
        .iter()
        .filter(|b| {
            b.terminator.as_ref().is_some_and(|t| {
                t.origin == Origin::Source(span) && matches!(t.kind, TerminatorKind::Return { .. })
            })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one original return edge {span:?}")
    };
    block
}
fn return_value(block: &Block) -> EntityId {
    let TerminatorKind::Return { values } = &block.terminator.as_ref().unwrap().kind else {
        panic!("actual Return")
    };
    let [value] = values.as_slice() else {
        panic!("one owned String result")
    };
    EntityId::Value(*value)
}
fn selected_call<'a>(
    program: &Program,
    function: &'a Function,
    at: Span,
    callee_at: Span,
) -> &'a Instruction {
    let [callee] = program
        .modules
        .iter()
        .flat_map(|m| &m.functions)
        .filter(|f| f.origin == Origin::Source(callee_at))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual typed target")
    };
    one(function.instructions.iter().filter(|r| {
        r.origin == Origin::Source(at)
            && matches!(r.operation,Operation::DirectCall{callee:actual,..} if actual==callee.id())
    }))
}
fn call_arguments(row: &Instruction) -> &[EntityId] {
    let Operation::DirectCall {
        receiver: None,
        arguments,
        ..
    } = &row.operation
    else {
        panic!("actual lowered normal call")
    };
    arguments
}
pub(super) fn check(program: &Program, f: &Function, sources: &SourceMap, s: Sites) {
    let same = |actual, expected| from_same_producer(f, actual, expected);
    let lines = selected_call(program, f, s.lines, s.lines_decl);
    let owner = result(lines);
    let [incoming @ EntityId::Loan(_)] = f
        .block(f.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("one incoming note Borrow")
    };
    let [note] = call_arguments(lines) else {
        panic!("one actual lines operand")
    };
    assert!(
        same(*note, *incoming),
        "lines uses original incoming note loan"
    );
    assert!(!f.instructions.iter().any(|r|matches!(r.operation,Operation::BorrowEnd{loan} if same(EntityId::Loan(loan),*incoming))),"never retire caller's note Borrow");
    let root=one(f.instructions.iter().filter(|r|r.origin==Origin::Source(s.loop_at)&&matches!(r.operation,Operation::RootPlace{owner:actual} if same(EntityId::Value(actual),owner))));
    let place = result(root);
    let source=one(f.instructions.iter().filter(|r|r.origin==Origin::Source(s.loop_at)&&matches!(r.operation,Operation::BorrowBegin{place:actual,kind:LoanKind::Shared} if same(EntityId::Place(actual),place))));
    let source_loan = result(source);
    let length=one(f.instructions.iter().filter(|r|r.origin==Origin::Source(s.loop_at)&&matches!(r.operation,Operation::ContainerLength{owner:actual} if same(actual,source_loan))));
    let zero = one(f.instructions.iter().filter(|r| {
        r.origin == Origin::Source(s.loop_at)
            && r.operation == Operation::Constant(ScalarConstant::Integer(0))
    }));
    let compare=one(f.instructions.iter().filter(|r|r.origin==Origin::Source(s.loop_at)&&matches!(r.operation,Operation::Compare{operator:ComparisonOperator::LessThan,left,right} if same(EntityId::Value(left),result(zero))&&same(EntityId::Value(right),result(length)))));
    let provider = f.block(compare.block).unwrap();
    before(provider, &[lines, root, source, length, zero, compare]);
    let early = returned(f, s.early);
    let late = returned(f, s.late);
    let exhausted = returned(f, s.exhausted);
    let term = provider.terminator.as_ref().unwrap();
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        panic!("actual length branch")
    };
    assert!(same(EntityId::Value(*condition), result(compare)));
    assert_eq!(when_false.target, exhausted.id);
    let row_block = f.block(when_true.target).unwrap();
    let element_place=one(rows(f,row_block).filter(|r|r.origin==Origin::Source(s.loop_at)&&matches!(r.operation,Operation::ContainerElementPlace{owner:actual,index} if same(actual,source_loan)&&same(EntityId::Value(index),result(zero)))));
    let element=one(rows(f,row_block).filter(|r|r.origin==Origin::Source(s.loop_at)&&matches!(r.operation,Operation::BorrowBegin{place:actual,kind:LoanKind::Shared} if same(EntityId::Place(actual),result(element_place)))));
    let row_loan = result(element);
    let trim = selected_call(program, f, s.trim, s.trim_decl);
    let [trim_arg] = call_arguments(trim) else {
        panic!("one row trim operand")
    };
    assert!(same(*trim_arg, row_loan));
    let raw = result(trim);
    let starts = selected_call(program, f, s.starts, s.starts_decl);
    let raw_root=one(rows(f,row_block).filter(|r|r.origin==Origin::Source(s.starts_receiver)&&matches!(r.operation,Operation::RootPlace{owner:actual} if same(EntityId::Value(actual),raw))));
    let raw_guard=one(rows(f,row_block).filter(|r|r.origin==Origin::Source(s.starts_receiver)&&matches!(r.operation,Operation::BorrowBegin{place:actual,kind:LoanKind::Shared} if same(EntityId::Place(actual),result(raw_root)))));
    let colon = one(rows(f, row_block).filter(|r| {
        r.origin == Origin::Source(s.starts_colon)
            && matches!(&r.operation,Operation::StringLiteral{bytes,..} if bytes.as_slice()==b":")
    }));
    let colon_root=one(rows(f,row_block).filter(|r|r.origin==Origin::Source(s.starts_colon)&&matches!(r.operation,Operation::RootPlace{owner:actual} if same(EntityId::Value(actual),result(colon)))));
    let colon_guard=one(rows(f,row_block).filter(|r|r.origin==Origin::Source(s.starts_colon)&&matches!(r.operation,Operation::BorrowBegin{place:actual,kind:LoanKind::Shared} if same(EntityId::Place(actual),result(colon_root)))));
    let raw_loan = result(raw_guard);
    let colon_loan = result(colon_guard);
    let exact_arguments = |args: &[EntityId]| matches!(args,[receiver,arg] if same(*receiver,raw_loan)&&same(*arg,colon_loan));
    assert_ne!(raw_loan, colon_loan);
    assert!(
        exact_arguments(call_arguments(starts)),
        "actual source-qualified startsWith receiver and colon argument, in order"
    );
    let mut swapped = call_arguments(starts).to_vec();
    swapped.swap(0, 1);
    assert!(
        !exact_arguments(&swapped),
        "the same real Shared String loans swapped must fail source proof"
    );
    let guard_end = |loan| {
        one(rows(f,row_block).filter(|r|r.origin==Origin::Source(s.starts)&&matches!(r.operation,Operation::BorrowEnd{loan:actual} if same(EntityId::Loan(actual),loan))))
    };
    let colon_drop=one(rows(f,row_block).filter(|r|r.origin==Origin::Source(s.starts_colon)&&matches!(r.operation,Operation::Drop{owner:actual} if same(EntityId::Value(actual),result(colon)))));
    before(
        row_block,
        &[
            element_place,
            element,
            trim,
            raw_root,
            raw_guard,
            colon,
            colon_root,
            colon_guard,
            starts,
            guard_end(colon_loan),
            guard_end(raw_loan),
            colon_drop,
        ],
    );
    assert_eq!(
        rows(f, row_block)
            .filter(|r| matches!(r.operation, Operation::BorrowEnd { .. }))
            .count(),
        2
    );
    assert_eq!(
        rows(f, row_block)
            .filter(|r| matches!(r.operation, Operation::Drop { .. }))
            .count(),
        1,
        "only the colon temporary is retired before the guard branch"
    );
    let guard = row_block.terminator.as_ref().unwrap();
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &guard.kind
    else {
        panic!("actual original inverted startsWith guard")
    };
    assert_eq!(guard.origin, Origin::Source(s.guard_at));
    assert!(same(EntityId::Value(*condition), result(starts)));
    // Original !startsWith true returns raw; the physical un-negated
    // startsWith result false must take that exact return edge.
    assert_eq!(when_false.target, early.id);
    assert_eq!(when_true.target, late.id);
    assert!(same(return_value(early), raw));
    let initial = selected_call(program, f, s.initial, s.initial_decl);
    assert!(call_arguments(initial).is_empty());
    let env = result(initial);
    let tail = selected_call(program, f, s.value, s.value_decl);
    let [raw_arg, env_arg] = call_arguments(tail) else {
        panic!("actual tail pair")
    };
    assert!(same(return_value(late), result(tail)));
    let raw_place=one(rows(f,late).filter(|r|matches!(r.operation,Operation::RootPlace{owner:actual} if same(EntityId::Value(actual),raw))));
    let env_place=one(rows(f,late).filter(|r|matches!(r.operation,Operation::RootPlace{owner:actual} if same(EntityId::Value(actual),env))));
    let raw_begin=one(rows(f,late).filter(|r|matches!(r.operation,Operation::BorrowBegin{place:actual,kind:LoanKind::Shared} if same(EntityId::Place(actual),result(raw_place)))));
    let env_begin=one(rows(f,late).filter(|r|matches!(r.operation,Operation::BorrowBegin{place:actual,kind:LoanKind::Exclusive} if same(EntityId::Place(actual),result(env_place)))));
    assert!(same(*raw_arg, result(raw_begin)) && same(*env_arg, result(env_begin)));
    let end = |block: &Block, loan: EntityId| {
        one(rows(f,block).filter(|r|matches!(r.operation,Operation::BorrowEnd{loan:actual} if same(EntityId::Loan(actual),loan))))
    };
    let drop = |block: &Block, owner: EntityId| {
        one(rows(f,block).filter(|r|matches!(r.operation,Operation::Drop{owner:actual} if same(EntityId::Value(actual),owner))))
    };
    let taken=one(rows(f,late).filter(|r|matches!(r.operation,Operation::RootPlaceTake{owner:actual,place} if same(EntityId::Value(actual),env)&&same(EntityId::Place(place),result(env_place)))));
    before(
        late,
        &[
            initial,
            raw_place,
            raw_begin,
            env_place,
            env_begin,
            tail,
            end(late, result(env_begin)),
            end(late, result(raw_begin)),
            taken,
            drop(late, raw),
            drop(late, result(taken)),
            end(late, row_loan),
            end(late, source_loan),
            drop(late, owner),
        ],
    );
    before(
        early,
        &[
            end(early, row_loan),
            end(early, source_loan),
            drop(early, owner),
        ],
    );
    before(
        exhausted,
        &[end(exhausted, source_loan), drop(exhausted, owner)],
    );
    let empty = one(rows(f, exhausted)
        .filter(|r| matches!(&r.operation,Operation::StringLiteral{bytes,..} if bytes.is_empty())));
    assert!(same(return_value(exhausted), result(empty)));
    for (block, ends, drops) in [(early, 2, 1), (late, 4, 3), (exhausted, 1, 1)] {
        assert_eq!(
            rows(f, block)
                .filter(|r| matches!(r.operation, Operation::BorrowEnd { .. }))
                .count(),
            ends
        );
        assert_eq!(
            rows(f, block)
                .filter(|r| matches!(r.operation, Operation::Drop { .. }))
                .count(),
            drops
        );
        let retired = drop(block, owner);
        assert_eq!(retired.origin, Origin::Source(s.lines));
        assert_eq!(sources.slice(retired.origin.span()), Ok("note.lines()"));
        println!(
            "actual strict return path {:?} provider End/Drop exactly once; {:?} {:?}",
            block.id,
            end(block, source_loan).id,
            retired.id
        );
    }
}
