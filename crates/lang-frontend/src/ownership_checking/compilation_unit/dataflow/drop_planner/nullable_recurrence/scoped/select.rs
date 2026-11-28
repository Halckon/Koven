//! Structural admission for one local concrete nullable slot.
use super::*;
use crate::{
    name_resolution::UnitReferenceTarget,
    parser::{AssignmentOperator, FunctionForm, Item, LiteralKind, NameMarker, VariableKind},
    type_checking::{ParameterMode, UnitSequentialIterationBinding},
};

type Symbols = std::collections::HashMap<crate::source::Span, Option<UnitSymbolId>>;

#[derive(Default)]
pub(super) struct NameIndex {
    bindings: std::cell::OnceCell<Symbols>,
    references: std::cell::OnceCell<Symbols>,
}
impl NameIndex {
    fn bindings(&self, names: &crate::name_resolution::CompilationUnitNames) -> &Symbols {
        self.bindings.get_or_init(|| {
            let mut map = Symbols::new();
            for source in names.source_units() {
                for symbol in source
                    .resolution()
                    .symbols()
                    .iter()
                    .filter(|symbol| !symbol.is_synthetic())
                {
                    map.entry(symbol.span())
                        .and_modify(|value| *value = None)
                        .or_insert(Some(UnitSymbolId::new(source.source_unit(), symbol.id())));
                }
            }
            map
        })
    }
    fn references(&self, names: &crate::name_resolution::CompilationUnitNames) -> &Symbols {
        self.references.get_or_init(|| {
            let mut map = Symbols::new();
            for reference in names.references() {
                let target = match reference.target() {
                    UnitReferenceTarget::Symbol(symbol)
                        if symbol.source_unit() == reference.source_unit() =>
                    {
                        Some(*symbol)
                    }
                    _ => None,
                };
                map.entry(reference.span())
                    .and_modify(|value| *value = None)
                    .or_insert(target);
            }
            map
        })
    }
}

pub(super) fn select(
    sources: &std::collections::HashMap<crate::source::SourceId, &crate::parser::ParsedFile>,
    names: &crate::name_resolution::CompilationUnitNames,
    typed: &CompilationUnitTypes,
    owner: DeclarationId,
    index: &NameIndex,
) -> Option<NullableLoopSite> {
    let declaration = names.index().declarations().get(owner.index())?;
    if declaration.id() != owner {
        return None;
    }
    let unit = declaration.source_unit();
    let source = names.index().source_units().get(unit.index())?;
    let parsed = *sources.get(&source.source_id())?;
    if !parsed.diagnostics().is_empty() {
        return None;
    }
    let ast = parsed.ast();
    let statement = |id| ast.statements().get(id).ok().map(|node| node.payload());
    let expression = |id| ast.expressions().get(id).ok();
    let q = |id| UnitExpressionId::new(unit, id);
    let item = UnitItemId::new(unit, declaration.root());
    let Item::Function {
        form: FunctionForm::ImplicitUnitBlock(scope),
        parameters,
        ..
    } = ast.items().get(item.item()).ok()?.payload()
    else {
        return None;
    };
    let [param] = parameters.as_slice() else {
        return None;
    };
    let Statement::Block { elements } = statement(*scope)? else {
        return None;
    };
    let [first, second] = elements.as_slice() else {
        return None;
    };
    if !matches!(statement(*first)?, Statement::LocalVariable { .. })
        || !matches!(statement(*second)?, Statement::For { .. })
    {
        return None;
    }
    let binding = |name| {
        let NameMarker::Present(at) = name else {
            return None;
        };
        index
            .bindings(names)
            .get(&at)
            .copied()
            .flatten()
            .filter(|symbol| symbol.source_unit() == unit)
    };
    let reference = |id| {
        let node = expression(id)?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        index
            .references(names)
            .get(&node.span())
            .copied()
            .flatten()
            .filter(|symbol| symbol.source_unit() == unit)
    };
    let flags = binding(param.name)?;
    let [formal] = typed
        .signatures()
        .declaration(owner)?
        .callable()?
        .parameters()
    else {
        return None;
    };
    if formal.symbol() != Some(flags) || formal.mode() != ParameterMode::Borrow {
        return None;
    }
    let statements = |id| match statement(id)? {
        Statement::Block { elements } | Statement::ControlBody { elements } => {
            Some(elements.as_slice())
        }
        _ => None,
    };
    let tail = |id| match statement(id)? {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let local = |id, expected| {
        let Statement::LocalVariable { declaration } = statement(id)? else {
            return None;
        };
        let Item::Variable {
            name,
            kind,
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (*kind == expected).then_some((binding(*name)?, *initializer))
    };

    let [seed, provider] = statements(*scope)? else {
        return None;
    };
    let (saved, initializer) = local(*seed, VariableKind::Var)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(absent),
        ..
    } = expression(initializer)?.payload()
    else {
        return None;
    };
    let single = |id| {
        tail(id).or_else(|| {
            let [only] = statements(id)? else {
                return None;
            };
            tail(*only)
        })
    };
    let null_seed = single(*absent)?;
    if !matches!(
        expression(*condition)?.payload(),
        Expression::Literal(LiteralKind::Boolean(false))
    ) || !matches!(
        expression(null_seed)?.payload(),
        Expression::Literal(LiteralKind::Null)
    ) {
        return None;
    }
    let Expression::Group { expression: thin } = expression(single(*then_branch)?)?.payload()
    else {
        return None;
    };
    let Expression::Lambda {
        move_span: Some(_),
        body,
        parameters,
        ..
    } = expression(*thin)?.payload()
    else {
        return None;
    };
    if !parameters.is_empty()
        || !matches!(statement(*body)?, Statement::LambdaBody { elements } if elements.is_empty())
    {
        return None;
    }

    let Statement::For { source, body, .. } = statement(*provider)? else {
        return None;
    };
    if reference(*source) != Some(flags) {
        return None;
    }
    let provider = UnitStatementId::new(unit, *provider);
    let descriptor = typed.sequential_iteration(provider)?;
    let UnitSequentialIterationBinding::Name(element) = descriptor.binding() else {
        return None;
    };
    if typed.types().get(descriptor.element_type())
        != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
    {
        return None;
    }
    let [root, current, test] = statements(*body)? else {
        return None;
    };
    let (root, constructor) = local(*root, VariableKind::Val)?;
    let (current, formation) = local(*current, VariableKind::Val)?;
    let constructor_fact = typed.container_construction(q(constructor))?;
    let Expression::Call { arguments, .. } = expression(constructor)?.payload() else {
        return None;
    };
    let [only] = arguments.as_slice() else {
        return None;
    };
    if !matches!(
        expression(only.value)?.payload(),
        Expression::Literal(LiteralKind::Integer(_))
    ) || constructor_fact.kind() != crate::type_checking::ContainerConstructionKind::ListForm
        || typed.types().get(constructor_fact.element_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
    {
        return None;
    }
    let Expression::Lambda {
        move_span: Some(_),
        body: lambda,
        parameters,
        ..
    } = expression(formation)?.payload()
    else {
        return None;
    };
    let Statement::LambdaBody { elements } = statement(*lambda)? else {
        return None;
    };
    let [reader] = elements.as_slice() else {
        return None;
    };
    let reader = tail(*reader)?;
    let Expression::Call { arguments, .. } = expression(reader)?.payload() else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let checked_reader = typed.call(q(reader))?;
    let UnitCallTarget::Declaration(reader_decl) = checked_reader.target() else {
        return None;
    };
    let [reader_formal] = checked_reader.arguments() else {
        return None;
    };
    if !parameters.is_empty()
        || reference(argument.value) != Some(root)
        || reader_formal.mode() != ParameterMode::Borrow
        || reader_formal.parameter_type() != constructor_fact.container_type()
        || checked_reader.borrow_return().is_some()
        || checked_reader.receiver().is_some()
        || checked_reader.aborts()
        || !checked_reader.instance().type_arguments().is_empty()
    {
        return None;
    }

    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = expression(tail(*test)?)?.payload()
    else {
        return None;
    };
    if reference(*condition) != Some(*element) {
        return None;
    }
    let write = |id| {
        let id = tail(id)?;
        let Expression::Assignment {
            target,
            value,
            operator: AssignmentOperator::Assign,
            ..
        } = expression(id)?.payload()
        else {
            return None;
        };
        let checked = typed.assignment(q(id))?;
        (reference(*target) == Some(saved)
            && reference(*value) == Some(current)
            && checked.target() == q(*target)
            && checked.value() == q(*value)
            && checked.falls_through())
        .then_some(q(id))
    };
    let [publish] = statements(*then_branch)? else {
        return None;
    };
    let [prior, invoke_block, replace] = statements(*other)? else {
        return None;
    };
    let (old, take) = local(*prior, VariableKind::Val)?;
    let Expression::NonNullAssert { operand, .. } = expression(take)?.payload() else {
        return None;
    };
    let Statement::Block { elements } = statement(*invoke_block)? else {
        return None;
    };
    let [used] = elements.as_slice() else {
        return None;
    };
    let (_, call) = local(*used, VariableKind::Val)?;
    let Expression::Call {
        callee, arguments, ..
    } = expression(call)?.payload()
    else {
        return None;
    };
    if reference(*operand) != Some(saved)
        || reference(*callee) != Some(old)
        || !arguments.is_empty()
    {
        return None;
    }
    Some(NullableLoopSite {
        owner,
        item,
        scope: UnitStatementId::new(unit, *scope),
        null_seed: q(null_seed),
        provider_source: (q(*source), flags),
        iteration_body: (UnitStatementId::new(unit, *body), q(*condition)),
        backing: (root, q(constructor), q(only.value)),
        reader: (q(reader), reader_decl),
        provider,
        element: *element,
        saved,
        current,
        formation: q(formation),
        writes: [write(*publish)?, write(*replace)?],
        take: q(take),
        old,
        call: q(call),
    })
}
