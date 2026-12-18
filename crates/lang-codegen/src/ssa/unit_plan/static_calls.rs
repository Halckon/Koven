//! Storage planning excludes only the non-value expressions of selected static calls.
use lang_frontend::{
    ast::ExpressionId,
    parser::{BinaryOperator, Expression},
};

use super::*;

pub(in crate::ssa) fn static_call_callees(
    parsed: &ParsedFile,
    instance: &UnitPlannedInstance,
    typed: &CompilationUnitTypes,
    include_declarations: bool,
) -> Result<BTreeSet<UnitExpressionId>, LoweringError> {
    static_call_callees_within(
        parsed,
        instance.source_unit(),
        instance.span(),
        typed,
        include_declarations,
    )
}

/// 按模板源单元与源码范围收集静态调用的非值表达式；实例尚未落定的规划阶段
/// （如析构可达性）也据此排除 companion 限定名，避免把类型名当作值布局。
pub(in crate::ssa::unit_plan) fn static_call_callees_within(
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    span: Span,
    typed: &CompilationUnitTypes,
    include_declarations: bool,
) -> Result<BTreeSet<UnitExpressionId>, LoweringError> {
    let mut callees = BTreeSet::new();
    for call in typed.calls() {
        let expression = call.expression();
        if expression.source_unit() != source_unit {
            continue;
        }
        let companion = match call.target() {
            UnitCallTarget::Declaration(target)
                if include_declarations
                    && typed
                        .signatures()
                        .declaration(target)
                        .and_then(|signature| signature.callable())
                        .is_some() =>
            {
                None
            }
            UnitCallTarget::Symbol(symbol) if call.receiver().is_none() => Some(symbol),
            _ => continue,
        };
        let node = parsed
            .ast()
            .expressions()
            .get(expression.expression())
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if !span_contains(span, node.span()) {
            continue;
        }
        let callee = match node.payload() {
            Expression::Call { callee, .. } => callee,
            // SPEC-0973：顺序容器 `in` 登记的调用没有 callee 表达式。
            Expression::Binary {
                operator: BinaryOperator::In | BinaryOperator::NotIn,
                ..
            } => continue,
            // 可信扩展属性读取（`recv.prop` / `recv?.prop`）以 Member 节点登记零参调用，没有独立的 callee 子表达式。
            Expression::Member { .. } => continue,
            _ => return Err(lowering_error(LoweringErrorKind::MissingFact, node.span())),
        };
        if let Some(symbol) = companion {
            let Some(qualifier) = companion_qualifier(parsed, typed, expression, *callee, symbol)?
            else {
                continue;
            };
            mark_static_chain(parsed, expression, qualifier, true, &mut callees)?;
        }
        mark_static_chain(parsed, expression, *callee, false, &mut callees)?;
    }
    Ok(callees)
}

/// A selected companion symbol proves its qualifier is a type name, even if the
/// qualifier's template type mentions the enclosing declaration's parameters.
fn companion_qualifier(
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    call: UnitExpressionId,
    mut callee: ExpressionId,
    symbol: UnitSymbolId,
) -> Result<Option<ExpressionId>, LoweringError> {
    loop {
        let node = parsed
            .ast()
            .expressions()
            .get(callee)
            .map_err(|_| LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        match node.payload() {
            Expression::Group { expression } => callee = *expression,
            Expression::Member { receiver, .. } => {
                let qualifier = UnitExpressionId::new(call.source_unit(), *receiver);
                let owner = typed.expression_type(qualifier).and_then(|ty| {
                    let UnitTypeKind::Nominal { declaration, .. } = typed.types().get(ty)? else {
                        return None;
                    };
                    typed.signatures().declaration(*declaration)?.nominal()
                });
                return Ok(owner
                    .is_some_and(|nominal| {
                        nominal
                            .companion_members()
                            .iter()
                            .any(|member| member.target() == UnitCallableTarget::Symbol(symbol))
                    })
                    .then_some(*receiver));
            }
            _ => return Ok(None),
        }
    }
}

fn mark_static_chain(
    parsed: &ParsedFile,
    call: UnitExpressionId,
    mut expression: ExpressionId,
    qualified_type: bool,
    callees: &mut BTreeSet<UnitExpressionId>,
) -> Result<(), LoweringError> {
    loop {
        let node = parsed
            .ast()
            .expressions()
            .get(expression)
            .map_err(|_| LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        callees.insert(UnitExpressionId::new(call.source_unit(), expression));
        expression = match node.payload() {
            Expression::Group { expression } => *expression,
            Expression::Member { receiver, .. } if qualified_type => *receiver,
            _ => return Ok(()),
        };
    }
}

#[cfg(test)]
mod tests {
    use lang_frontend::name_resolution::index_compilation_unit;

    use super::*;
    use crate::ssa::unit_lower_test_support::parsed;

    #[test]
    fn static_callee_chain_marks_groups_but_keeps_call_arguments() {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(
            &mut sources,
            "groups.ko",
            "fun target(value: Int): Unit {}\nfun entry(): Unit { ((target))(1) }",
        );
        let (call_id, call) = file
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| matches!(node.payload(), Expression::Call { .. }))
            .unwrap();
        let Expression::Call {
            callee, arguments, ..
        } = call.payload()
        else {
            unreachable!();
        };
        let inputs = [SourceUnitInput::new("root", "groups.ko", source, &file)];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let source_unit = index.source_units()[0].id();
        let call_id = UnitExpressionId::new(source_unit, call_id);
        let mut excluded = BTreeSet::new();
        // This private AST-chain test starts after the descriptor's static-role gate.
        mark_static_chain(&file, call_id, *callee, false, &mut excluded).unwrap();
        assert_eq!(excluded.len(), 3, "two groups and the selected name");
        assert!(!excluded.contains(&call_id));
        assert!(!excluded.contains(&UnitExpressionId::new(source_unit, arguments[0].value)));
    }
}
