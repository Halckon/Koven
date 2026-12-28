//! Strict physical evidence for the two original scalar/String driver programs.
use crate::ssa::model::{
    BlockId, ComparisonOperator, EntityId, Function, FunctionId, InstructionId, LoanKind,
    Operation, Origin, ScalarConstant, TerminatorKind, ValueId,
};
use lang_frontend::source::SourceMap;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
struct Sites {
    call: InstructionId,
    compare: ValueId,
    drop: InstructionId,
}
pub(super) fn authored(
    function: &Function,
    sources: &SourceMap,
    row: &crate::ssa::model::Instruction,
    text: &str,
) -> bool {
    matches!(&row.origin,Origin::Source(span) if span.source_id()==function.origin.span().source_id() && sources.slice(*span)==Ok(text))
}
fn one_value(row: &crate::ssa::model::Instruction) -> Option<ValueId> {
    let [EntityId::Value(id)] = row.results.as_slice() else {
        return None;
    };
    Some(*id)
}
fn one_loan(row: &crate::ssa::model::Instruction) -> Option<crate::ssa::model::LoanId> {
    let [EntityId::Loan(id)] = row.results.as_slice() else {
        return None;
    };
    Some(*id)
}
fn one_place(row: &crate::ssa::model::Instruction) -> Option<crate::ssa::model::PlaceId> {
    let [EntityId::Place(id)] = row.results.as_slice() else {
        return None;
    };
    Some(*id)
}
pub(super) fn borrowed_operand(
    function: &Function,
    sources: &SourceMap,
    rows: &[&crate::ssa::model::Instruction],
    text: &str,
    operation: impl FnOnce(&Operation) -> bool,
) -> Option<(ValueId, crate::ssa::model::LoanId)> {
    let [literal, place, borrow] = rows else {
        return None;
    };
    let value = one_value(literal)?;
    let place_id = one_place(place)?;
    let loan = one_loan(borrow)?;
    (operation(&literal.operation)&&matches!(place.operation,Operation::RootPlace{owner} if owner==value)&&matches!(borrow.operation,Operation::BorrowBegin{place,kind:LoanKind::Shared} if place==place_id) && rows.iter().all(|row|authored(function,sources,row,text))).then_some((value,loan))
}
fn comparison(
    function: &Function,
    target: FunctionId,
    sources: &SourceMap,
    call_text: &str,
    scalar: i128,
    string: &str,
    printed: i128,
) -> Option<(Sites, BlockId)> {
    let [call] = function
        .instructions
        .iter()
        .filter(|row| {
            authored(function, sources, row, call_text)
                && matches!(row.operation, Operation::DirectCall { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    let block = function.block(call.block)?;
    let rows = block
        .instructions
        .iter()
        .map(|id| function.instruction(*id))
        .collect::<Option<Vec<_>>>()?;
    let [
        a0,
        a1,
        a2,
        b0,
        b1,
        b2,
        actual,
        end_b,
        end_a,
        drop,
        integer,
        compare,
    ] = rows.as_slice()
    else {
        return None;
    };
    let a_text = scalar.to_string();
    let b_text = format!("\"{string}\"");
    let rhs_text = printed.to_string();
    let comparison_text = format!("{call_text} == {printed}");
    let (_, a) = borrowed_operand(
        function,
        sources,
        &[*a0, *a1, *a2],
        &a_text,
        |op| matches!(op,Operation::Constant(ScalarConstant::Integer(n)) if *n==scalar),
    )?;
    let (owner, b) = borrowed_operand(
        function,
        sources,
        &[*b0, *b1, *b2],
        &b_text,
        |op| matches!(op,Operation::StringLiteral{bytes,..} if bytes==string.as_bytes()),
    )?;
    let returned = one_value(actual)?;
    let cmp = one_value(compare)?;
    let rhs = one_value(integer)?;
    if actual.id != call.id
        || !matches!(&actual.operation,Operation::DirectCall{callee,receiver:None,arguments} if *callee==target&&arguments.as_slice()==[EntityId::Loan(a),EntityId::Loan(b)])
        || !matches!(end_b.operation,Operation::BorrowEnd{loan} if loan==b)
        || !matches!(end_a.operation,Operation::BorrowEnd{loan} if loan==a)
        || !matches!(drop.operation,Operation::Drop{owner:actual} if actual==owner)
        || ![*end_a, *end_b]
            .iter()
            .all(|row| authored(function, sources, row, call_text))
        || !authored(function, sources, drop, &b_text)
        || !matches!(integer.operation,Operation::Constant(ScalarConstant::Integer(n)) if n==printed)
        || !authored(function, sources, integer, &rhs_text)
        || !matches!(compare.operation,Operation::Compare{operator:ComparisonOperator::Equal,left,right} if left==returned&&right==rhs)
        || !authored(function, sources, compare, &comparison_text)
        || [end_b, end_a, drop]
            .iter()
            .any(|row| !row.results.is_empty())
    {
        return None;
    }
    Some((
        Sites {
            call: call.id,
            compare: cmp,
            drop: drop.id,
        },
        block.id,
    ))
}
fn output(function: &Function, sources: &SourceMap) -> Option<(InstructionId, BlockId)> {
    let [print] = function
        .instructions
        .iter()
        .filter(|row| {
            matches!(
                row.operation,
                Operation::PrintString { .. } | Operation::PrintLiteral { .. }
            )
        })
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    if !authored(function, sources, print, r#"println("ok")"#) {
        return None;
    }
    let block = function.block(print.block)?;
    let rows = block
        .instructions
        .iter()
        .map(|id| function.instruction(*id))
        .collect::<Option<Vec<_>>>()?;
    match rows.as_slice() {
        [only]
            if only.id == print.id
                && matches!(&only.operation,Operation::PrintLiteral{bytes} if bytes==b"ok\n") => {}
        [a, b, c, actual, end, drop] => {
            let (owner, loan) = borrowed_operand(
                function,
                sources,
                &[*a, *b, *c],
                r#""ok""#,
                |op| matches!(op,Operation::StringLiteral{bytes,..} if bytes==b"ok"),
            )?;
            if actual.id != print.id
                || !matches!(actual.operation,Operation::PrintString{value} if value==loan)
                || !matches!(end.operation,Operation::BorrowEnd{loan:actual} if actual==loan)
                || !matches!(drop.operation,Operation::Drop{owner:actual} if actual==owner)
                || !authored(function, sources, end, r#"println("ok")"#)
                || !authored(function, sources, drop, r#""ok""#)
            {
                return None;
            }
        }
        _ => return None,
    }
    Some((print.id, block.id))
}
// Evaluate the actual emitted control edges using only the two authored
// comparison results as symbolic inputs. This accepts direct branch form or
// a real Boolean phi, but never a reordered or eager RHS call.
fn trace(
    function: &Function,
    sites: [Sites; 2],
    print: InstructionId,
    cases: [bool; 2],
) -> Option<BTreeSet<BlockId>> {
    let mut values = BTreeMap::from([(sites[0].compare, cases[0]), (sites[1].compare, cases[1])]);
    let mut block = function.entry_block()?;
    let mut visited = BTreeSet::new();
    let mut observed = Vec::new();
    loop {
        if !visited.insert(block) {
            return None;
        }
        let current = function.block(block)?;
        for &id in &current.instructions {
            let row = function.instruction(id)?;
            if sites.iter().any(|site| site.call == id || site.drop == id) || id == print {
                observed.push(id);
            }
            if let Operation::Constant(ScalarConstant::Boolean(value)) = row.operation {
                values.insert(one_value(row)?, value);
            }
        }
        let edge = match &current.terminator.as_ref()?.kind {
            TerminatorKind::Branch(edge) => edge,
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                if *values.get(condition)? {
                    when_true
                } else {
                    when_false
                }
            }
            TerminatorKind::Return { values } if values.is_empty() => break,
            _ => return None,
        };
        let target = function.block(edge.target)?;
        if edge.arguments.len() != target.parameters.len() {
            return None;
        }
        for (actual, formal) in edge.arguments.iter().zip(&target.parameters) {
            let (EntityId::Value(actual), EntityId::Value(formal)) = (*actual, *formal) else {
                return None;
            };
            let value = *values.get(&actual)?;
            values.insert(formal, value);
        }
        block = edge.target;
    }
    let mut expected = vec![sites[0].call, sites[0].drop];
    if cases[0] {
        expected.extend([sites[1].call, sites[1].drop]);
        if cases[1] {
            expected.push(print);
        }
    }
    (observed == expected).then_some(visited)
}
fn oracle(
    function: &Function,
    target: FunctionId,
    sources: &SourceMap,
    expected: [(i128, &str, i128); 2],
) -> Option<()> {
    let [(a, a_text, a_result), (b, b_text, b_result)] = expected;
    let (first, first_block) = comparison(
        function,
        target,
        sources,
        &format!("f({a}, \"{a_text}\")"),
        a,
        a_text,
        a_result,
    )?;
    let (second, second_block) = comparison(
        function,
        target,
        sources,
        &format!("f({b}, \"{b_text}\")"),
        b,
        b_text,
        b_result,
    )?;
    let (print, print_block) = output(function, sources)?;
    if BTreeSet::from([first_block, second_block, print_block]).len() != 3
        || function.entry_block() != Some(first_block)
    {
        return None;
    }
    // No extra semantic instructions may be hidden in control-only blocks.
    for block in &function.blocks {
        if [first_block, second_block, print_block].contains(&block.id) {
            continue;
        }
        for id in &block.instructions {
            let row = function.instruction(*id)?;
            if !matches!(
                row.operation,
                Operation::Constant(ScalarConstant::Boolean(_))
            ) {
                return None;
            }
        }
    }
    let mut seen = BTreeSet::new();
    for values in [[false, false], [false, true], [true, false], [true, true]] {
        seen.extend(trace(function, [first, second], print, values)?);
    }
    (seen.len() == function.blocks.len()).then_some(())
}
pub(super) fn assert_original(
    function: &Function,
    target: FunctionId,
    sources: &SourceMap,
    case: &str,
) {
    let expected = match case {
        "unused-shared-compound" => [(4, "a", 5), (-1, "b", 0)],
        "unused-shared-loop" => [(5, "a", 5), (0, "b", 1)],
        _ => panic!("original R03 driver only"),
    };
    oracle(function, target, sources, expected)
        .expect("actual lazy calls, each exact operand/loan/cleanup, and guarded output");
    let mut wrong = function.clone();
    let call = wrong
        .instructions
        .iter_mut()
        .find(|row| matches!(row.operation,Operation::DirectCall{callee,..}if callee==target))
        .unwrap();
    let Operation::DirectCall { arguments, .. } = &mut call.operation else {
        unreachable!()
    };
    arguments.swap(0, 1);
    assert!(
        oracle(&wrong, target, sources, expected).is_none(),
        "wrong physical argument order"
    );
    let mut wrong = function.clone();
    let entry = wrong.entry_block().unwrap();
    let term = wrong.blocks[entry.index()].terminator.as_mut().unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &mut term.kind
    else {
        panic!("actual lhs split")
    };
    std::mem::swap(when_true, when_false);
    assert!(
        oracle(&wrong, target, sources, expected).is_none(),
        "wrong short circuit polarity"
    );
    let mut wrong = function.clone();
    let drop = wrong
        .instructions
        .iter_mut()
        .find(|row| matches!(row.operation, Operation::Drop { .. }))
        .unwrap();
    // Same source row but wrong cleanup operation; not a claim this changed SSA is valid.
    drop.operation = Operation::PrintLiteral {
        bytes: b"extra\n".to_vec(),
    };
    assert!(
        oracle(&wrong, target, sources, expected).is_none(),
        "wrong output or missing temporary retirement"
    );
}
