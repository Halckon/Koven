//! TM-X03: the exact source declaration contract; the caller consumes its
//! separately authenticated ownership handoff in the ordinary Refine inputs.
use lang_frontend::{
    name_resolution::{
        CompilationUnitNames, DeclarationId, SymbolKind, UnitReferenceTarget, UnitSymbolId,
    },
    ownership_checking::{
        BorrowReturnOriginFact, BorrowSourceLoan, UnitLoanTarget, UnitPreflightFacts,
    },
    parser::{
        Expression, FunctionBody, FunctionForm, Item, NameMarker, ParameterModeMarker, ParsedFile,
    },
    source::Span,
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CompilationUnitTypes, ParameterMode,
        UnitCallableSignature, UnitCallableTarget, UnitExpressionId, UnitTypeId,
    },
};

#[derive(Clone, Copy)]
pub(in crate::ssa) struct NonSourceInoutCallProof {
    pub(in crate::ssa) source_arg: UnitExpressionId,
    pub(in crate::ssa) aux_arg: UnitExpressionId,
    pub(in crate::ssa) source_root: UnitSymbolId,
    pub(in crate::ssa) aux_root: UnitSymbolId,
    pub(in crate::ssa) source_loan: BorrowSourceLoan<UnitExpressionId>,
    pub(in crate::ssa) binding: UnitSymbolId,
}

pub(in crate::ssa) fn has_inout(callable: &UnitCallableSignature) -> bool {
    callable
        .parameters()
        .iter()
        .any(|p| p.mode() == ParameterMode::Inout)
}

pub(in crate::ssa) fn signature(
    typed: &CompilationUnitTypes,
    callable: &UnitCallableSignature,
) -> Option<(DeclarationId, UnitTypeId, UnitSymbolId, UnitSymbolId)> {
    let UnitCallableTarget::Declaration(declaration) = callable.target() else {
        return None;
    };
    let string = typed.types().builtin(BuiltinType::String)?;
    let contract = callable.borrow_return()?;
    let [source, aux] = callable.parameters() else {
        return None;
    };
    let (a, b) = (source.symbol()?, aux.symbol()?);
    (callable.receiver().is_none()
        && callable.extension_receiver_symbol().is_none()
        && callable.has_body()
        && callable.type_parameters().is_empty()
        && callable.return_type() == string
        && contract.origin() == BorrowReturnOrigin::Parameter(0)
        && source.mode() == ParameterMode::Borrow
        && aux.mode() == ParameterMode::Inout
        && source.ty() == string
        && aux.ty() == string
        && a != b
        && a.source_unit() == b.source_unit())
    .then_some((declaration, string, a, b))
}

pub(in crate::ssa) type ReturnFact = BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>;
pub(in crate::ssa) type Origins<'a> = std::collections::HashMap<Span, Option<&'a ReturnFact>>;

pub(in crate::ssa) fn origin_index(owned: &dyn UnitPreflightFacts) -> Origins<'_> {
    let mut rows = Origins::new();
    for fact in owned.borrow_return_origins() {
        rows.entry(fact.declaration_span())
            .and_modify(|row| *row = None)
            .or_insert(Some(fact));
    }
    rows
}

pub(in crate::ssa) fn declaration(
    parsed: &ParsedFile,
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    origins: &Origins<'_>,
    callable: &UnitCallableSignature,
) -> Option<()> {
    let (decl, string, a, b) = signature(typed, callable)?;
    let row = names.index().declarations().get(decl.index())?;
    let unit = row.source_unit();
    let name_unit = names.source_units().get(unit.index())?;
    let source_unit = names.index().source_units().get(unit.index())?;
    if row.id() != decl
        || row.kind() != SymbolKind::Function
        || row.name_span() != callable.name_span()
        || a.source_unit() != unit
        || b.source_unit() != unit
        || name_unit.source_unit() != unit
        || source_unit.id() != unit
        || source_unit.source_id() != parsed.source_id()
    {
        return None;
    }
    let ast = parsed.ast();
    let node = ast.items().get(row.root()).ok()?;
    let Item::Function {
        name: NameMarker::Present(name),
        extension_receiver: None,
        type_parameters,
        parameters,
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Expression { expression, .. },
                ..
            },
        ..
    } = node.payload()
    else {
        return None;
    };
    let [source, aux] = parameters.as_slice() else {
        return None;
    };
    if *name != row.name_span()
        || !type_parameters.is_empty()
        || !matches!(
            source.mode_marker,
            None | Some(ParameterModeMarker::Borrow(_))
        )
        || !matches!(aux.mode_marker, Some(ParameterModeMarker::Inout(_)))
    {
        return None;
    }
    let symbols = name_unit.resolution().symbols();
    for (parameter, root) in [(source, a), (aux, b)] {
        let NameMarker::Present(marker) = parameter.name else {
            return None;
        };
        let symbol = symbols.get(root.symbol().index())?;
        if symbol.id() != root.symbol()
            || symbol.span() != marker
            || symbol.kind() != SymbolKind::ValueParameter
            || symbol.is_synthetic()
            || typed.symbol_type(root) != Some(string)
        {
            return None;
        }
    }
    let value = ast.expressions().get(*expression).ok()?;
    let [reference] = names.references_at(unit, value.span()) else {
        return None;
    };
    let id = UnitExpressionId::new(unit, *expression);
    if !matches!(value.payload(), Expression::Name)
        || reference.source_unit() != unit
        || reference.target() != &UnitReferenceTarget::Symbol(a)
        || typed.expression_type(id) != Some(string)
        || typed.call(id).is_some()
    {
        return None;
    }
    let marker = callable.borrow_return()?.marker_span();
    let fact = (*origins.get(&marker)?)?;
    (fact.expression()==id
        && matches!(fact.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root()==a)).then_some(())
}
