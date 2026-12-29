//! Independently verify the exact effectful condition and its real callee.
use super::*;
use crate::ssa::model::FunctionId;

pub(super) fn assert_effectful_unit_condition(
    unit: &UnitSource,
    program: &Program,
    caller: &Function,
    expected: bool,
    expected_outputs: &[&str],
) -> FunctionId {
    let ast = unit.parsed().ast();
    let span = caller.origin.span();
    let [(if_node, condition, then_branch, else_branch)] = ast
        .expressions()
        .iter()
        .filter_map(|(_, node)| match *node.payload() {
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            } if node.span().source_id() == span.source_id()
                && span.start() <= node.span().start()
                && node.span().end() <= span.end() =>
            {
                Some((node, condition, then_branch, other))
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact authored caller If")
    };
    let condition_node = ast.expressions().get(condition).unwrap();
    let source = unit.names().names().index().source_units()[0].id();
    let condition_id = UnitExpressionId::new(source, condition);
    let typed = unit.types().call(condition_id).unwrap();
    let UnitCallTarget::Declaration(target) = typed.target() else {
        panic!("exact authored Boolean target");
    };
    assert!(typed.arguments().is_empty());
    let [call] = caller
        .instructions
        .iter()
        .filter(|row| matches!(row.operation, Operation::DirectCall { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("exactly one actual direct call")
    };
    let Operation::DirectCall {
        callee,
        receiver: None,
        arguments,
    } = &call.operation
    else {
        panic!("one actual ordinary call")
    };
    assert!(arguments.is_empty());
    assert_eq!(call.origin, Origin::Source(condition_node.span()));
    assert_eq!(Some(call.block), caller.entry_block());
    let [EntityId::Value(predicate)] = call.results.as_slice() else {
        panic!("actual call result");
    };
    assert_unit_condition_arms(
        unit,
        caller,
        (if_node.span(), then_branch, else_branch),
        *predicate,
        1,
    );
    let callee = *callee;
    let function = program
        .module(callee.module())
        .unwrap()
        .function(callee)
        .unwrap();
    assert_eq!(
        function.origin,
        Origin::Source(unit.declaration_span(target))
    );
    let ops = super::super::named_output_middle::operations(function);
    let (returned, prefix) = ops.split_last().expect("actual Boolean return");
    assert_eq!(prefix.len(), 6 * expected_outputs.len());
    assert!(matches!(expected_outputs, [_] | [_, _] | [_, _, _]));
    let mut output_entities = std::collections::BTreeSet::new();
    let mut last_span_end = function.origin.span().start();
    for (rows, text) in prefix.chunks_exact(6).zip(expected_outputs) {
        let [literal, root, begin, print, end, drop] = rows else {
            panic!("one actual output tape with exact cleanup order");
        };
        assert!(
            matches!(&literal.operation, Operation::StringLiteral { bytes, .. } if bytes.as_slice() == text.as_bytes())
        );
        let authored_literal = format!(r#""{text}""#);
        assert_eq!(
            unit.sources().slice(literal.origin.span()),
            Ok(authored_literal.as_str())
        );
        let [EntityId::Value(owner)] = literal.results.as_slice() else {
            panic!("actual literal owner");
        };
        assert!(output_entities.insert(EntityId::Value(*owner)));
        assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
        let [EntityId::Place(place)] = root.results.as_slice() else {
            panic!("actual literal place");
        };
        assert!(output_entities.insert(EntityId::Place(*place)));
        assert_eq!(
            begin.operation,
            Operation::BorrowBegin {
                place: *place,
                kind: LoanKind::Shared
            }
        );
        let [EntityId::Loan(loan)] = begin.results.as_slice() else {
            panic!("actual short loan");
        };
        assert!(output_entities.insert(EntityId::Loan(*loan)));
        assert_eq!(print.operation, Operation::PrintString { value: *loan });
        let authored_print = format!(r#"println("{text}")"#);
        let site = print.origin.span();
        assert_eq!(unit.sources().slice(site), Ok(authored_print.as_str()));
        assert_eq!(site.source_id(), function.origin.span().source_id());
        assert!(
            site.start() >= last_span_end,
            "actual authored output order"
        );
        last_span_end = site.end();
        for row in rows {
            let span = row.origin.span();
            assert_eq!(span.source_id(), site.source_id());
            assert!(site.start() <= span.start() && span.end() <= site.end());
        }
        assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
        assert_eq!(drop.operation, Operation::Drop { owner: *owner });
    }
    assert!(returned.origin.span().start() >= last_span_end);
    assert_eq!(
        returned.operation,
        Operation::Constant(ScalarConstant::Boolean(expected))
    );
    assert_eq!(
        unit.sources().slice(returned.origin.span()),
        Ok(if expected { "true" } else { "false" })
    );
    let [EntityId::Value(value)] = returned.results.as_slice() else {
        panic!("actual Boolean return")
    };
    assert_eq!(function.instructions.len(), 6 * expected_outputs.len() + 1);
    let [entry] = function.blocks.as_slice() else {
        panic!("single exact effectful body")
    };
    assert!(entry.parameters.is_empty());
    assert!(matches!(&entry.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return {values} if values.as_slice() == [*value]));
    callee
}
