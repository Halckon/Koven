//! SPEC-0341 P3 numeric extension: a source-only proof shared by the ordinary
//! ownership receipt and Refine. It grants no loan or production emission.
use crate::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::{
        CompilationUnitNames, DeclarationId, SourceUnitId, SymbolKind, UnitReferenceTarget,
        UnitSymbolId,
    },
    parser::{
        Expression, FloatLiteralKind, FunctionBody, FunctionForm, IntegerLiteralKind, Item,
        LiteralKind, NameMarker, ParameterModeMarker, ParsedFile, Statement,
    },
    source::Span,
    type_checking::{
        BuiltinType, CallableResultSource, CompilationUnitTypes, Copyability, ExpressionCategory,
        ParameterMode, UnitCallableTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
        UnitTypeRefId,
    },
};

/// Only the two newly authorized Copyable result representations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedNumericLoanResult {
    /// Builtin signed 64-bit integer.
    Long,
    /// Builtin 32-bit floating-point value.
    Float,
}

/// Classify only the exact supported builtin Copyable result types.
pub fn named_numeric_loan_result(
    typed: &CompilationUnitTypes,
    ty: UnitTypeId,
) -> Option<NamedNumericLoanResult> {
    // Only intrinsic scalar candidates are relevant. Do not recursively
    // query the capability of unrelated nominal/nullable return types.
    let result = match typed.types().get(ty)? {
        UnitTypeKind::Builtin(BuiltinType::Long) => NamedNumericLoanResult::Long,
        UnitTypeKind::Builtin(BuiltinType::Float) => NamedNumericLoanResult::Float,
        _ => return None,
    };
    (typed.copyability(ty) == Copyability::Copyable).then_some(result)
}

/// Actual authored callee identity and bounded syntax, not a receipt.
#[derive(Clone, Copy, Debug)]
pub struct NamedNumericLoanCallee {
    /// Authored declaration root in the verified source AST.
    pub item: ItemId,
    /// Source-qualified identity of the sole Borrow String formal.
    pub formal: UnitSymbolId,
    /// Exact authored function span in the verified source.
    pub scope: Span,
    /// Authored expressions in control, condition, true arm, false arm order.
    pub expressions: [ExpressionId; 4],
    /// Authored branch statements in true, false order.
    pub branches: [StatementId; 2],
}

/// One same-source ordinary Borrow String callee; only a closed literal
/// Boolean condition and two typed suffixed numeric literal arms qualify.
pub fn named_numeric_loan_callee(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    unit: SourceUnitId,
    declaration: DeclarationId,
    result: UnitTypeId,
) -> Option<NamedNumericLoanCallee> {
    let kind = named_numeric_loan_result(typed, result)?;
    let string = typed.types().builtin(BuiltinType::String)?;
    let boolean = typed.types().builtin(BuiltinType::Boolean)?;
    let record = names.index().declarations().get(declaration.index())?;
    let source = names.index().source_units().get(unit.index())?;
    let name_unit = names.source_units().get(unit.index())?;
    if record.id() != declaration
        || record.kind() != SymbolKind::Function
        || record.source_unit() != unit
        || source.id() != unit
        || source.source_id() != parsed.source_id()
        || name_unit.source_unit() != unit
        || record.name_span().source_id() != parsed.source_id()
    {
        return None;
    }
    let signature = typed.signatures().declaration(declaration)?.callable()?;
    let [formal] = signature.parameters() else {
        return None;
    };
    let root = formal.symbol()?;
    if signature.target() != UnitCallableTarget::Declaration(declaration)
        || signature.name_span() != record.name_span()
        || !signature.has_body()
        || signature.receiver().is_some()
        || signature.extension_receiver_symbol().is_some()
        || !signature.type_parameters().is_empty()
        || signature.result_source() != CallableResultSource::Owned
        || signature.return_type() != result
        || formal.mode() != ParameterMode::Borrow
        || formal.ty() != string
        || root.source_unit() != unit
    {
        return None;
    }
    let ast = parsed.ast();
    let node = ast.items().get(record.root()).ok()?;
    let Item::Function {
        name: NameMarker::Present(name),
        extension_receiver: None,
        type_parameters,
        parameters,
        form:
            FunctionForm::Explicit {
                type_ref,
                result_source: None,
                body:
                    FunctionBody::Expression {
                        expression: control,
                        ..
                    },
                ..
            },
        ..
    } = node.payload()
    else {
        return None;
    };
    let [parameter] = parameters.as_slice() else {
        return None;
    };
    let NameMarker::Present(marker) = parameter.name else {
        return None;
    };
    let symbol = name_unit
        .resolution()
        .symbols()
        .get(root.symbol().index())?;
    if *name != record.name_span()
        || !type_parameters.is_empty()
        || !matches!(
            parameter.mode_marker,
            None | Some(ParameterModeMarker::Borrow(_))
        )
        || symbol.id() != root.symbol()
        || symbol.kind() != SymbolKind::ValueParameter
        || symbol.is_synthetic()
        || symbol.span() != marker
        || formal.span() != parameter.span
        || typed.symbol_type(root) != Some(string)
        || typed.type_ref_type(UnitTypeRefId::new(unit, *type_ref)) != Some(result)
    {
        return None;
    }
    let scope = node.span();
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = ast.expressions().get(*control).ok()?.payload()
    else {
        return None;
    };
    let branches = [*then_branch, *other];
    let mut tails = Vec::with_capacity(2);
    for branch in branches {
        let stmt = ast.statements().get(branch).ok()?;
        let Statement::Expression { expression } = stmt.payload() else {
            return None;
        };
        let tail = ast.expressions().get(*expression).ok()?;
        if stmt.span() != tail.span() {
            return None;
        }
        let literal = match kind {
            NamedNumericLoanResult::Long => matches!(
                tail.payload(),
                Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Long))
            ),
            NamedNumericLoanResult::Float => matches!(
                tail.payload(),
                Expression::Literal(LiteralKind::Float(FloatLiteralKind::Float))
            ),
        };
        if !literal {
            return None;
        }
        tails.push(*expression);
    }
    let [yes, no] = tails.as_slice() else {
        return None;
    };
    let Expression::Literal(LiteralKind::Boolean(flag)) =
        ast.expressions().get(*condition).ok()?.payload()
    else {
        return None;
    };
    let expressions = [*control, *condition, *yes, *no];
    for (i, expression) in expressions.into_iter().enumerate() {
        let id = UnitExpressionId::new(unit, expression);
        let span = ast.expressions().get(expression).ok()?.span();
        if expressions[..i].contains(&expression)
            || span.source_id() != scope.source_id()
            || span.start() < scope.start()
            || span.end() > scope.end()
            || typed.expression_type(id) != Some(if i == 1 { boolean } else { result })
            || typed.expression_category(id) != Some(ExpressionCategory::Temporary)
            || typed.expression_falls_through(id) != Some(true)
            || typed.call(id).is_some()
            || typed.result_propagation(id).is_some()
            || !names.references_at(unit, span).is_empty()
        {
            return None;
        }
    }
    let id = UnitExpressionId::new(unit, *control);
    if typed.ordinary_boolean_outcomes(UnitExpressionId::new(unit, *condition)) != (true, true)
        || typed.syntactic_if_outcomes(id) != (*flag, !*flag)
    {
        return None;
    }
    Some(NamedNumericLoanCallee {
        item: record.root(),
        formal: root,
        scope,
        expressions,
        branches,
    })
}

/// The new P3 caller is exactly one explicit Unit block containing the
/// direct one-argument call. No generic, receiver, named/mode syntax or extra
/// statement can inherit this separate numeric addition.
pub fn named_numeric_loan_caller(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    unit: SourceUnitId,
    item: ItemId,
    call: ExpressionId,
    target: DeclarationId,
) -> Option<ExpressionId> {
    let ast = parsed.ast();
    let node = ast.items().get(item).ok()?;
    let Item::Function {
        extension_receiver: None,
        type_parameters,
        parameters,
        form:
            FunctionForm::Explicit {
                type_ref,
                result_source: None,
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = node.payload()
    else {
        return None;
    };
    let [parameter] = parameters.as_slice() else {
        return None;
    };
    if !type_parameters.is_empty()
        || !matches!(parameter.mode_marker, Some(ParameterModeMarker::Own(_)))
        || typed.type_ref_type(UnitTypeRefId::new(unit, *type_ref))
            != Some(typed.types().builtin(BuiltinType::Unit)?)
    {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [only] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = ast.statements().get(*only).ok()?.payload() else {
        return None;
    };
    if *expression != call {
        return None;
    }
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = ast.expressions().get(call).ok()?.payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let callee = ast.expressions().get(*callee).ok()?;
    if !type_arguments.is_empty()
        || argument.named_prefix.is_some()
        || argument.mode_marker.is_some()
        || !matches!(callee.payload(), Expression::Name)
        || !matches!(
            ast.expressions().get(argument.value).ok()?.payload(),
            Expression::Name
        )
    {
        return None;
    }
    let [reference] = names.references_at(unit, callee.span()) else {
        return None;
    };
    if reference.source_unit() != unit
        || reference.target() != &UnitReferenceTarget::Declaration(target)
    {
        return None;
    }
    Some(argument.value)
}
