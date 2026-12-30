//! Actual checked Add success/abort and its exact source equality consumer.
use super::*;
use crate::ssa::model::{
    AbortReason, BlockId, CheckedArithmeticOperator, ComparisonOperator, FunctionId, InstructionId,
    ValueId,
};
use lang_frontend::source::Span;

#[derive(Clone, Copy)]
struct Authored {
    add: Span,
    left: Span,
    right: Span,
    outer: Option<(Span, Span)>,
    compare: Span,
    rhs: Span,
    scope: Span,
    then_arm: Span,
    else_arm: Span,
}

fn value(row: &crate::ssa::model::Instruction) -> Option<ValueId> {
    let [EntityId::Value(value)] = row.results.as_slice() else {
        return None;
    };
    Some(*value)
}

fn incoming(function: &Function, target: BlockId) -> Vec<BlockId> {
    function
        .blocks
        .iter()
        .flat_map(|block| {
            block
                .terminator
                .iter()
                .flat_map(|term| term.kind.targets())
                .filter(move |id| *id == target)
                .map(move |_| block.id)
        })
        .collect()
}

/// Identify from source, not from the baseline's already chosen predicates or targets.
fn exact(
    function: &Function,
    source: Authored,
    expected_right: i128,
) -> Option<(InstructionId, BlockId)> {
    let entry = function.block(function.entry_block()?)?;
    let [left, right, add] = entry.instructions.as_slice() else {
        return None;
    };
    let (left, right, add) = (
        function.instruction(*left)?,
        function.instruction(*right)?,
        function.instruction(*add)?,
    );
    if left.origin != Origin::Source(source.left)
        || right.origin != Origin::Source(source.right)
        || left.operation != Operation::Constant(ScalarConstant::Integer(1))
        || right.operation != Operation::Constant(ScalarConstant::Integer(0))
        || add.origin != Origin::Source(source.add)
        || add.operation
            != (Operation::CheckedArithmetic {
                operator: CheckedArithmeticOperator::Add,
                left: value(left)?,
                right: value(right)?,
            })
    {
        return None;
    }
    let [EntityId::Value(sum), EntityId::Value(failed)] = add.results.as_slice() else {
        return None;
    };
    let term = entry.terminator.as_ref()?;
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        return None;
    };
    if *condition != *failed
        || term.origin != Origin::Source(source.add)
        || when_true.target == when_false.target
    {
        return None;
    }
    let abort = function.block(when_true.target)?;
    let success = function.block(when_false.target)?;
    if incoming(function, abort.id) != [entry.id]
        || incoming(function, success.id) != [entry.id]
        || !abort.instructions.is_empty()
    {
        return None;
    }
    let abort_term = abort.terminator.as_ref()?;
    let Some(AbortReason::CheckedArithmetic {
        operator: CheckedArithmeticOperator::Add,
        divisor,
    }) = &abort_term.abort
    else {
        return None;
    };
    let same = |actual, expected| {
        crate::ssa::refine_subset_tests::from_same_producer(
            function,
            EntityId::Value(actual),
            EntityId::Value(expected),
        )
    };
    if !matches!(abort_term.kind, TerminatorKind::Abort)
        || abort_term.origin != Origin::Source(source.add)
        || !same(*divisor, value(right)?)
    {
        return None;
    }
    let mut blocks = std::collections::BTreeSet::from([entry.id, abort.id, success.id]);
    let (success, sum) = if let Some((outer_span, outer_rhs)) = source.outer {
        let [rhs, add] = success.instructions.as_slice() else {
            return None;
        };
        let (rhs, add) = (function.instruction(*rhs)?, function.instruction(*add)?);
        if rhs.origin != Origin::Source(outer_rhs)
            || rhs.operation != Operation::Constant(ScalarConstant::Integer(0))
            || add.origin != Origin::Source(outer_span)
        {
            return None;
        }
        let Operation::CheckedArithmetic {
            operator: CheckedArithmeticOperator::Add,
            left,
            right,
        } = add.operation
        else {
            return None;
        };
        if !same(left, *sum) || right != value(rhs)? || left == right {
            return None;
        }
        let [EntityId::Value(outer_sum), EntityId::Value(outer_failed)] = add.results.as_slice()
        else {
            return None;
        };
        let term = success.terminator.as_ref()?;
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &term.kind
        else {
            return None;
        };
        if *condition != *outer_failed || term.origin != Origin::Source(outer_span) {
            return None;
        }
        let outer_abort = function.block(when_true.target)?;
        let outer_success = function.block(when_false.target)?;
        if incoming(function, outer_abort.id) != [success.id]
            || incoming(function, outer_success.id) != [success.id]
            || !outer_abort.instructions.is_empty()
            || !blocks.insert(outer_abort.id)
            || !blocks.insert(outer_success.id)
        {
            return None;
        }
        let term = outer_abort.terminator.as_ref()?;
        let Some(AbortReason::CheckedArithmetic {
            operator: CheckedArithmeticOperator::Add,
            divisor,
        }) = &term.abort
        else {
            return None;
        };
        if !matches!(term.kind, TerminatorKind::Abort)
            || term.origin != Origin::Source(outer_span)
            || !same(*divisor, value(rhs)?)
        {
            return None;
        }
        (outer_success, outer_sum)
    } else {
        (success, sum)
    };
    let [rhs, compare] = success.instructions.as_slice() else {
        return None;
    };
    let (rhs, compare) = (function.instruction(*rhs)?, function.instruction(*compare)?);
    if rhs.origin != Origin::Source(source.rhs)
        || rhs.operation != Operation::Constant(ScalarConstant::Integer(expected_right))
        || compare.origin != Origin::Source(source.compare)
    {
        return None;
    }
    let Operation::Compare {
        operator: ComparisonOperator::Equal,
        left: actual_left,
        right: actual_right,
    } = compare.operation
    else {
        return None;
    };
    if !same(actual_left, *sum) || actual_right != value(rhs)? || actual_left == actual_right {
        return None;
    }
    let term = success.terminator.as_ref()?;
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        return None;
    };
    if *condition != value(compare)?
        || term.origin != Origin::Source(source.scope)
        || when_true.target == when_false.target
    {
        return None;
    }
    let mut join = None;
    let mut arms = Vec::new();
    for (edge, (span, integer)) in [
        (when_true, (source.then_arm, 0)),
        (when_false, (source.else_arm, 1)),
    ] {
        let arm = function.block(edge.target)?;
        if incoming(function, arm.id) != [success.id] {
            return None;
        }
        arms.push(arm.id);
        let [literal] = arm.instructions.as_slice() else {
            return None;
        };
        let literal = function.instruction(*literal)?;
        if literal.origin != Origin::Source(span)
            || literal.operation != Operation::Constant(ScalarConstant::Integer(integer))
        {
            return None;
        }
        let result = value(literal)?;
        match &arm.terminator.as_ref()?.kind {
            TerminatorKind::Return { values } if values.as_slice() == [result] => {
                if join.is_some() {
                    return None;
                }
            }
            TerminatorKind::Branch(edge) => {
                let target = function.block(edge.target)?;
                let [position] = edge
                    .arguments
                    .iter()
                    .enumerate()
                    .filter_map(|(i, arg)| (*arg == EntityId::Value(result)).then_some(i))
                    .collect::<Vec<_>>()[..]
                else {
                    return None;
                };
                let EntityId::Value(returned) = *target.parameters.get(position)? else {
                    return None;
                };
                if !target.instructions.is_empty()
                    || !matches!(&target.terminator.as_ref()?.kind, TerminatorKind::Return { values } if values.as_slice() == [returned])
                {
                    return None;
                }
                if join
                    .replace(target.id)
                    .is_some_and(|prior| prior != target.id)
                {
                    return None;
                }
            }
            _ => return None,
        }
    }
    if !blocks.insert(arms[0]) || !blocks.insert(arms[1]) {
        return None;
    }
    if let Some(join) = join {
        let mut preds = incoming(function, join);
        preds.sort();
        arms.sort();
        if preds != arms || !blocks.insert(join) {
            return None;
        }
    }
    let expected_instructions = if source.outer.is_some() { 9 } else { 7 };
    if blocks.len() != function.blocks.len() || function.instructions.len() != expected_instructions
    {
        return None;
    }
    Some((compare.id, success.id))
}

pub(super) fn assert_nested_unit_arithmetic(
    unit: &UnitSource,
    program: &mut Program,
    entry: FunctionId,
    right: i128,
) {
    let ast = unit.parsed().ast();
    let scope = unit.declaration_span(unit.declaration("entry", SymbolKind::Function));
    let [(if_node, condition, then_branch, else_branch)] = ast
        .expressions()
        .iter()
        .filter_map(|(_, node)| match *node.payload() {
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            } if node.span().source_id() == scope.source_id()
                && node.span().start() >= scope.start()
                && node.span().end() <= scope.end() =>
            {
                Some((node, condition, then_branch, other))
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored If")
    };
    let comparison = ast.expressions().get(condition).unwrap();
    let Expression::Binary {
        left: add_id,
        right: rhs,
        ..
    } = *comparison.payload()
    else {
        panic!("authored equality")
    };
    let outer = ast.expressions().get(add_id).unwrap();
    let Expression::Binary {
        left: candidate,
        operator: lang_frontend::parser::BinaryOperator::Add,
        right: outer_rhs,
        ..
    } = *outer.payload()
    else {
        panic!("authored outer checked Add")
    };
    let candidate = ast.expressions().get(candidate).unwrap();
    let (add, outer) = if matches!(
        candidate.payload(),
        Expression::Binary {
            operator: lang_frontend::parser::BinaryOperator::Add,
            ..
        }
    ) {
        (
            candidate,
            Some((
                outer.span(),
                ast.expressions().get(outer_rhs).unwrap().span(),
            )),
        )
    } else {
        (outer, None)
    };
    let Expression::Binary {
        left,
        right: add_right,
        ..
    } = *add.payload()
    else {
        panic!("authored checked Add")
    };
    let source = Authored {
        add: add.span(),
        left: ast.expressions().get(left).unwrap().span(),
        right: ast.expressions().get(add_right).unwrap().span(),
        outer,
        compare: comparison.span(),
        rhs: ast.expressions().get(rhs).unwrap().span(),
        scope: if_node.span(),
        then_arm: ast.statements().get(then_branch).unwrap().span(),
        else_arm: ast.statements().get(else_branch).unwrap().span(),
    };
    let baseline = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap()
        .clone();
    let (compare, predicate) = exact(&baseline, source, right)
        .expect("actual checked Add failure/success and exact condition arms");
    let mut wrong_operand = baseline.clone();
    let Operation::Compare {
        left, right: rhs, ..
    } = &mut wrong_operand.instructions[compare.index()].operation
    else {
        unreachable!()
    };
    std::mem::swap(left, rhs);
    let mut wrong_polarity = baseline.clone();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &mut wrong_polarity.blocks[predicate.index()]
        .terminator
        .as_mut()
        .unwrap()
        .kind
    else {
        unreachable!()
    };
    std::mem::swap(when_true, when_false);
    for mutation in [wrong_operand, wrong_polarity] {
        *program
            .module_mut(entry.module())
            .unwrap()
            .function_mut(entry)
            .unwrap() = mutation;
        verify_program(program)
            .expect("same-type source-wrong mutation remains structurally valid");
        assert!(
            exact(
                program
                    .module(entry.module())
                    .unwrap()
                    .function(entry)
                    .unwrap(),
                source,
                right
            )
            .is_none(),
            "independent exact source oracle rejects mutation"
        );
    }
    *program
        .module_mut(entry.module())
        .unwrap()
        .function_mut(entry)
        .unwrap() = baseline;
}
