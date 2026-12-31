//! Private source nomination only. No Refine/ownership gate reads this plan yet.
//! Candidate identity is derived from real name/type/ownership products, before
//! any SSA operands exist. Construct one index for the compilation unit.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitCallableOrigin,
        UnitClosureCaptureDescriptor, UnitClosureCaptureSource,
    },
    parser::{
        AssignmentOperator, Expression, FunctionBody, FunctionForm, LiteralKind, Statement,
        StringPart, VariableKind,
    },
    type_checking::BuiltinType,
};

#[derive(Debug, PartialEq, Eq)]
struct SourcePlan {
    lexical: DeclarationId,
    source_unit: SourceUnitId,
    root: UnitSymbolId,
    root_initializer: UnitExpressionId,
    root_span: Span,
    writer_symbol: UnitSymbolId,
    writer: UnitExpressionId,
    writer_span: Span,
    writer_assignment: UnitExpressionId,
    writer_assignment_span: Span,
    writer_print: Option<UnitExpressionId>,
    wrapper_symbol: UnitSymbolId,
    wrapper: UnitExpressionId,
    wrapper_span: Span,
    ingress: UnitExpressionId,
    ingress_span: Span,
    calls: Vec<(UnitExpressionId, Span)>,
}

struct Index<'a> {
    captures: BTreeMap<UnitExpressionId, Vec<&'a UnitClosureCaptureDescriptor>>,
    refs: BTreeMap<UnitSymbolId, Vec<Span>>,
}

impl<'a> Index<'a> {
    fn new(names: &ValidatedCompilationUnitNames, owned: &'a dyn UnitLoweringFacts) -> Self {
        let mut this = Self {
            captures: BTreeMap::new(),
            refs: BTreeMap::new(),
        };
        for capture in owned.captures() {
            this.captures
                .entry(capture.lambda())
                .or_default()
                .push(capture);
        }
        for row in names.names().references() {
            if let UnitReferenceTarget::Symbol(symbol) = row.target() {
                this.refs.entry(*symbol).or_default().push(row.span());
            }
        }
        this
    }

    fn unique_capture(
        &self,
        lambda: UnitExpressionId,
        permission: LoanKind,
    ) -> Option<UnitSymbolId> {
        let [capture] = self.captures.get(&lambda)?.as_slice() else {
            return None;
        };
        if capture.mode() != ClosureCaptureMode::Shared
            || capture.effect() != ClosureCaptureEffect::Borrow
            || capture.borrow_kind() != Some(permission)
        {
            return None;
        }
        let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
            return None;
        };
        Some(symbol)
    }

    fn exact_refs(&self, symbol: UnitSymbolId, expected: &[Span]) -> bool {
        // Existing references are source-order indexed; the caller supplies AST order.
        self.refs.get(&symbol).is_some_and(|refs| refs == expected)
    }
}

fn nominate(
    index: &Index<'_>,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    parsed: &ParsedFile,
    lexical: DeclarationId,
) -> Option<SourcePlan> {
    let declaration = names.names().index().declarations().get(lexical.index())?;
    let source_unit = declaration.source_unit();
    let roster = names
        .names()
        .index()
        .source_units()
        .get(source_unit.index())?;
    let resolution = names
        .names()
        .source_units()
        .get(source_unit.index())?
        .resolution();
    let ast = parsed.ast();
    let exprs = ast.expressions();
    let stmts = ast.statements();
    let item = ast.items().get(declaration.root()).ok()?;
    let scope = item.span();
    if scope.source_id() != roster.source_id() {
        return None;
    }
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = item.payload()
    else {
        return None;
    };
    let signature = typed.signatures().declaration(lexical)?.callable()?;
    let unit = typed.types().builtin(BuiltinType::Unit)?;
    let int = typed.types().builtin(BuiltinType::Int)?;
    if signature.receiver().is_some()
        || signature.borrow_return().is_some()
        || !signature.parameters().is_empty()
        || signature.return_type() != unit
    {
        return None;
    }
    let Statement::Block { elements } = stmts.get(*body).ok()?.payload() else {
        return None;
    };
    let [root_stmt, writer_stmt, wrapper_stmt, invoke_stmt] = elements.as_slice() else {
        return None;
    };
    let variable = |statement: StatementId| {
        let Statement::LocalVariable { declaration } = stmts.get(statement).ok()?.payload() else {
            return None;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        Some((*kind, *name, *initializer))
    };
    let expression = |statement: StatementId| {
        let Statement::Expression { expression } = stmts.get(statement).ok()?.payload() else {
            return None;
        };
        Some(*expression)
    };
    let id = |expression| UnitExpressionId::new(source_unit, expression);
    let span = |expression| Some(exprs.get(expression).ok()?.span());
    let binding = |symbol: UnitSymbolId, expected: Span| {
        symbol.source_unit() == source_unit
            && resolution
                .symbols()
                .get(symbol.symbol().index())
                .is_some_and(|s| s.span() == expected)
    };
    let reference = |expression: ExpressionId| {
        let node = exprs.get(expression).ok()?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let [reference] = names.names().references_at(source_unit, node.span()) else {
            return None;
        };
        let UnitReferenceTarget::Symbol(symbol) = *reference.target() else {
            return None;
        };
        (symbol.source_unit() == source_unit).then_some(symbol)
    };
    let is_int = |expression| {
        matches!(
            exprs.get(expression).ok().map(|node| node.payload()),
            Some(Expression::Literal(LiteralKind::Integer(_)))
        ) && typed.expression_type(id(expression)) == Some(int)
    };
    let function_unit = |expression| {
        let ty = typed.expression_type(id(expression))?;
        match typed.types().get(ty)? {
            UnitTypeKind::Function {
                move_only: false,
                parameters,
                return_type,
            } if parameters.is_empty() && *return_type == unit => Some(()),
            _ => None,
        }
    };
    let (VariableKind::Var, root_name, initial) = variable(*root_stmt)? else {
        return None;
    };
    if !is_int(initial) {
        return None;
    }
    let (VariableKind::Val, writer_name, writer) = variable(*writer_stmt)? else {
        return None;
    };
    let (VariableKind::Val, wrapper_name, wrapper) = variable(*wrapper_stmt)? else {
        return None;
    };
    let writer_id = id(writer);
    let wrapper_id = id(wrapper);
    let root = index.unique_capture(writer_id, LoanKind::Exclusive)?;
    let writer_symbol = index.unique_capture(wrapper_id, LoanKind::Shared)?;
    if !binding(root, root_name)
        || !binding(writer_symbol, writer_name)
        || typed.symbol_type(root) != Some(int)
        || owned.closure(writer_id)?.move_owned()
        || owned.closure(wrapper_id)?.move_owned()
    {
        return None;
    }
    function_unit(writer)?;
    function_unit(wrapper)?;
    // Exact non-move, zero-argument literal formation with an actual entered body.
    let lambda = |expression| {
        let Expression::Lambda {
            move_span: None,
            parameters,
            body,
            ..
        } = exprs.get(expression).ok()?.payload()
        else {
            return None;
        };
        if !parameters.is_empty() || !owned.lambda_was_entered(id(expression)) {
            return None;
        }
        let Statement::LambdaBody { elements } = stmts.get(*body).ok()?.payload() else {
            return None;
        };
        Some(elements)
    };
    let writer_elements = lambda(writer)?;
    let (assignment, print) = match writer_elements.as_slice() {
        [assignment] => (expression(*assignment)?, None),
        [assignment, print] => (expression(*assignment)?, Some(expression(*print)?)),
        _ => return None,
    };
    let Expression::Assignment {
        target,
        operator,
        value,
        ..
    } = exprs.get(assignment).ok()?.payload()
    else {
        return None;
    };
    if !matches!(
        operator,
        AssignmentOperator::Assign | AssignmentOperator::AddAssign
    ) || reference(*target) != Some(root)
        || !is_int(*value)
    {
        return None;
    }
    let mut root_refs = vec![span(*target)?];
    if let Some(print) = print {
        let descriptor = typed.call(id(print))?;
        if !descriptor.prints_line()
            || descriptor.aborts()
            || owned.call_may_dispatch(id(print)) != Some(true)
        {
            return None;
        }
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = exprs.get(print).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        if !type_arguments.is_empty()
            || argument.named_prefix.is_some()
            || argument.mode_marker.is_some()
        {
            return None;
        }
        let Expression::String { parts } = exprs.get(argument.value).ok()?.payload() else {
            return None;
        };
        let [StringPart::Interpolation { expression, .. }] = parts.as_slice() else {
            return None;
        };
        if reference(*expression) != Some(root) {
            return None;
        }
        root_refs.push(span(*expression)?);
    }
    if !index.exact_refs(root, &root_refs) {
        return None;
    }
    let callable = |expression: ExpressionId, formation: UnitExpressionId| {
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = exprs.get(expression).ok()?.payload()
        else {
            return None;
        };
        let desc = typed.call(id(expression))?;
        if !arguments.is_empty()
            || !type_arguments.is_empty()
            || desc.target() != UnitCallTarget::FunctionValue
            || desc.return_type() != unit
            || desc.aborts()
            || owned.call_may_dispatch(id(expression)) != Some(true)
            || owned.callable_origin(id(*callee))?.origin() != UnitCallableOrigin::Lambda(formation)
        {
            return None;
        }
        Some((reference(*callee)?, span(*callee)?))
    };
    let wrapper_elements = lambda(wrapper)?;
    if !(1..=2).contains(&wrapper_elements.len()) {
        return None;
    }
    let mut calls = Vec::new();
    let mut writer_refs = Vec::new();
    for statement in wrapper_elements {
        let call = expression(*statement)?;
        let (callee, use_span) = callable(call, writer_id)?;
        if callee != writer_symbol {
            return None;
        }
        calls.push((id(call), span(call)?));
        writer_refs.push(use_span);
    }
    let ingress = expression(*invoke_stmt)?;
    let (wrapper_symbol, wrapper_ref) = callable(ingress, wrapper_id)?;
    if !binding(wrapper_symbol, wrapper_name)
        || wrapper_symbol == writer_symbol
        || !index.exact_refs(writer_symbol, &writer_refs)
        || !index.exact_refs(wrapper_symbol, &[wrapper_ref])
    {
        return None;
    }
    Some(SourcePlan {
        lexical,
        source_unit,
        root,
        root_initializer: id(initial),
        root_span: root_name,
        writer_symbol,
        writer: writer_id,
        writer_span: span(writer)?,
        writer_assignment: id(assignment),
        writer_assignment_span: span(assignment)?,
        writer_print: print.map(id),
        wrapper_symbol,
        wrapper: wrapper_id,
        wrapper_span: span(wrapper)?,
        ingress: id(ingress),
        ingress_span: span(ingress)?,
        calls,
    })
}

#[test]
fn source_nomination_uses_real_ordinary_names_types_captures_and_call_sites() {
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    use lang_frontend::{
        name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
    };
    for rooted in [false, true] {
        for (text, accepted) in [
            (
                "fun main() { var n = 0; val w = { n = 1 }; val x = { w() }; x() }",
                true,
            ),
            (
                r#"fun main() { var n = 0; val w = { n += 1; println("${n}") }; val x = { w(); w() }; x() }"#,
                true,
            ),
            (
                "fun main() { var n = 0; val w = { n = 1 }; val x = { w(); w(); w() }; x() }",
                false,
            ),
            (
                "fun main() { var n = 0; val w = { n = 1 }; val x = { w() }; x(); x() }",
                false,
            ),
        ] {
            let mut sources = SourceMap::new();
            let (source, file) = parsed(&mut sources, "wrapper.ko", text);
            let (_, foreign_file) = parsed(&mut sources, "foreign.ko", text);
            let inputs = [if rooted {
                SourceUnitInput::new("root", "wrapper.ko", source, &file)
            } else {
                SourceUnitInput::memory_document(source, &file)
            }];
            let (env, types) = standard_environments();
            let (names, typed, checked) = analyze(&sources, &inputs, &env, &types);
            let facts = checked.ownership();
            let index = Index::new(&names, facts);
            let main = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| d.name() == "main")
                .unwrap()
                .id();
            assert!(
                nominate(&index, &names, typed.types(), facts, &foreign_file, main).is_none(),
                "same-offset foreign source"
            );
            let selected = nominate(&index, &names, typed.types(), facts, &file, main);
            assert_eq!(selected.is_some(), accepted, "{text}: {selected:?}");
            if let Some(plan) = selected {
                assert_eq!(plan.lexical, main);
                assert_eq!(plan.root.source_unit(), plan.source_unit);
                assert_eq!(plan.writer_symbol.source_unit(), plan.source_unit);
                assert_eq!(plan.wrapper_symbol.source_unit(), plan.source_unit);
                assert_eq!(plan.root_initializer.source_unit(), plan.source_unit);
                assert_eq!(plan.writer_assignment.source_unit(), plan.source_unit);
                assert_eq!(plan.wrapper.source_unit(), plan.source_unit);
                assert_eq!(plan.ingress.source_unit(), plan.source_unit);
                assert_eq!(plan.root_span.source_id(), source);
                assert_eq!(plan.writer_assignment_span.source_id(), source);
                assert_eq!(plan.writer_print.is_some(), text.contains("println"));
                assert_eq!(plan.writer.source_unit(), plan.source_unit);
                assert_ne!(plan.writer_span, plan.wrapper_span);
                assert_ne!(plan.ingress_span, plan.wrapper_span);
                assert!(
                    plan.calls
                        .windows(2)
                        .all(|w| w[0].0 != w[1].0 && w[0].1 != w[1].1)
                );
            }
        }
    }
}
