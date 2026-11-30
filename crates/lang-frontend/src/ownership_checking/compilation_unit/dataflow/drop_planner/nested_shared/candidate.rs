//! Qualified declaration handoff for the exact checked nested source subset.
use super::*;
use std::collections::HashMap;

type SourceFiles<'a> = HashMap<crate::source::SourceId, Option<&'a crate::parser::ParsedFile>>;
type SymbolsAtSpan = HashMap<crate::source::Span, Option<UnitSymbolId>>;

fn prepare(
    files: &SourceFiles<'_>,
    names: &crate::name_resolution::CompilationUnitNames,
    symbols: &mut HashMap<crate::name_resolution::SourceUnitId, SymbolsAtSpan>,
    owner: crate::name_resolution::DeclarationId,
) -> Option<Request> {
    use crate::{
        parser::{
            AssignmentOperator, Expression, FunctionForm, Item, LiteralKind, NameMarker, Statement,
            VariableKind,
        },
        type_checking::UnitItemId,
    };
    let declaration = names
        .index()
        .declarations()
        .get(owner.index())
        .filter(|row| row.id() == owner)?;
    let source = declaration.source_unit();
    let source_id = names
        .index()
        .source_units()
        .get(source.index())?
        .source_id();
    let parsed = files.get(&source_id).copied().flatten()?;
    let ast = parsed.ast();
    let stmt = |id| ast.statements().get(id).ok().map(|node| node.payload());
    let expr = |id| ast.expressions().get(id).ok().map(|node| node.payload());
    let env = names.source_units().get(source.index())?.resolution();
    let indexed_symbols = symbols.entry(source).or_insert_with(|| {
        let mut table = SymbolsAtSpan::new();
        for row in env.symbols().iter().filter(|row| !row.is_synthetic()) {
            table
                .entry(row.span())
                .and_modify(|entry| *entry = None)
                .or_insert_with(|| Some(UnitSymbolId::new(source, row.id())));
        }
        table
    });
    let symbol = |name| {
        let NameMarker::Present(span) = name else {
            return None;
        };
        indexed_symbols.get(&span).copied().flatten()
    };
    let local = |id, want| {
        let Statement::LocalVariable { declaration } = stmt(id)? else {
            return None;
        };
        let Item::Variable {
            kind,
            name,
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (*kind == want).then_some((symbol(*name)?, *initializer))
    };
    let Item::Function {
        form: FunctionForm::ImplicitUnitBlock(scope),
        parameters,
        ..
    } = ast.items().get(declaration.root()).ok()?.payload()
    else {
        return None;
    };
    let [root, flags] = parameters.as_slice() else {
        return None;
    };
    let Statement::Block { elements } = stmt(*scope)? else {
        return None;
    };
    let [entry, provider, tail] = elements.as_slice() else {
        return None;
    };
    let (f, initial) = local(*entry, VariableKind::Var)?;
    let Expression::Lambda {
        body: initial_body,
        parameters: initial_parameters,
        ..
    } = expr(initial)?
    else {
        return None;
    };
    if !initial_parameters.is_empty()
        || !matches!(stmt(*initial_body), Some(Statement::LambdaBody { elements }) if elements.is_empty())
    {
        return None;
    }
    let (_, terminal) = local(*tail, VariableKind::Val)?;
    let Statement::For { body, .. } = stmt(*provider)? else {
        return None;
    };
    let Statement::Block { elements } = stmt(*body)? else {
        return None;
    };
    let [marker, child, assignment] = elements.as_slice() else {
        return None;
    };
    let (marker, marker_init) = local(*marker, VariableKind::Val)?;
    if !matches!(
        expr(marker_init),
        Some(Expression::Literal(LiteralKind::Integer(_)))
    ) {
        return None;
    }
    let (g, child) = local(*child, VariableKind::Val)?;
    let Statement::Expression {
        expression: assignment,
    } = stmt(*assignment)?
    else {
        return None;
    };
    let Expression::Assignment {
        value: wrapper,
        operator: AssignmentOperator::Assign,
        ..
    } = expr(*assignment)?
    else {
        return None;
    };
    let Expression::Lambda {
        body: wrapper_body, ..
    } = expr(*wrapper)?
    else {
        return None;
    };
    let Statement::LambdaBody { elements } = stmt(*wrapper_body)? else {
        return None;
    };
    let [marker_read, indirect] = elements.as_slice() else {
        return None;
    };
    let (_, marker_read) = local(*marker_read, VariableKind::Val)?;
    if !matches!(expr(marker_read), Some(Expression::Name)) {
        return None;
    }
    let (_, indirect_call) = local(*indirect, VariableKind::Val)?;
    let q = |id| UnitExpressionId::new(source, id);
    Some(std::rc::Rc::new(std::cell::RefCell::new(Watch {
        isolated_root: false,
        marker_read: q(marker_read),
        physical: Some(receipt::PendingPhysical {
            marker_init: q(marker_init),
            first: None,
            element: None,
            zero: None,
            selected: None,
            zero_holder: None,
            template: None,
        }),
        owner,
        item: UnitItemId::new(source, declaration.root()),
        reader_pending: None,
        held_residual_diagnostic: None,
        reader_result: None,
        wrapper: q(*wrapper),
        child: q(child),
        initial: q(initial),
        assignment: q(*assignment),
        provider: UnitStatementId::new(source, *provider),
        flags: symbol(flags.name)?,
        root: symbol(root.name)?,
        marker,
        g,
        f,
        obstruction: None,
        moved: None,
        committed: None,
        predecessor: None,
        zero_exhaustion: None,
        tail: *tail,
        terminal: q(terminal),
        selected_suffix: None,
        indirect_call: q(indirect_call),
        pending_indirect: None,
        completed_indirect: None,
        checked_marker: None,
        checked_move: None,
        checked_child: None,
        observed_fields: None,
    })))
}

pub(in crate::ownership_checking::compilation_unit) fn select_unit(
    inputs: &[crate::name_resolution::SourceUnitInput<'_>],
    names: &crate::name_resolution::CompilationUnitNames,
    typed: &crate::type_checking::CompilationUnitTypes,
) -> Option<Request> {
    use crate::type_checking::{BuiltinType, ParameterMode, UnitTypeKind};
    if !typed.has_valid_type_facts() {
        return None;
    }
    // Map lookup only: preserve declaration traversal and reject duplicate
    // SourceIds/spans instead of guessing from the first matching row.
    let mut files = SourceFiles::with_capacity(inputs.len());
    for input in inputs {
        files
            .entry(input.source_id())
            .and_modify(|entry| *entry = None)
            .or_insert_with(|| Some(input.parsed()));
    }
    let mut symbols = HashMap::new();
    let mut candidates = names.index().declarations().iter().filter_map(|decl| {
        let signature = typed.signatures().declaration(decl.id())?.callable()?;
        let [root, flags] = signature.parameters() else {
            return None;
        };
        if root.mode() != ParameterMode::Value
            || flags.mode() != ParameterMode::Borrow
            || root.ty() != flags.ty()
            || !signature.has_body()
            || signature.receiver().is_some()
            || !signature.type_parameters().is_empty()
            || typed.types().get(signature.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return None;
        }
        let request = prepare(&files, names, &mut symbols, decl.id())?;
        let provider = typed.sequential_iteration(request.borrow().provider)?;
        use crate::type_checking::{
            IterationProvider, SequentialContainerKind, UnitSequentialIterationBinding,
        };
        if provider.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
            || provider.binding() != &UnitSequentialIterationBinding::Discard
            || provider.source_type() != flags.ty()
            || typed.types().get(provider.element_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        {
            return None;
        }
        Some(request)
    });
    let selected = candidates.next()?;
    candidates.next().is_none().then_some(selected)
}
