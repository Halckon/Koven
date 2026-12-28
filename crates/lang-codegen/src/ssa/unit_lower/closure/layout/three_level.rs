//! Bounded three-layer synchronous Borrow: the third environment reborrows the
//! immediate parent's existing Shared capture of the outer invocation formal.
use super::*;
use lang_frontend::{
    name_resolution::DeclarationId,
    ownership_checking::{
        LoanKind as CheckedLoanKind, UnitCallArgumentOwnershipContract,
        UnitCallArgumentOwnershipKind, UnitClosureCaptureDescriptor, UnitClosureDescriptor,
        UnitLoanFact, UnitLoanTarget,
    },
    parser::ParsedFile,
    type_checking::{
        CallableResultSource, CompilationUnitTypes, ExpressionCategory, UnitCallTarget,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Edge {
    target: DeclarationId,
    call: UnitExpressionId,
    span: Span,
}

struct EdgeFacts<'a> {
    contracts: BTreeMap<UnitExpressionId, Option<&'a UnitCallArgumentOwnershipContract>>,
    loans: BTreeMap<UnitExpressionId, Option<&'a UnitLoanFact>>,
    closures: BTreeMap<UnitExpressionId, Option<UnitClosureDescriptor>>,
}

pub(super) struct ChainIndex {
    edges: BTreeMap<UnitExpressionId, Option<Edge>>,
    parents: BTreeMap<UnitExpressionId, Option<UnitExpressionId>>,
    captures: BTreeMap<UnitExpressionId, Vec<UnitClosureCaptureDescriptor>>,
}

fn insert_unique<T>(
    map: &mut BTreeMap<UnitExpressionId, Option<T>>,
    id: UnitExpressionId,
    data: T,
) {
    map.entry(id)
        .and_modify(|value| *value = None)
        .or_insert(Some(data));
}

fn int(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    builtin_type(typed, ty) == Some(BuiltinType::Int)
}

fn borrowed_int_callable(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    matches!(
        typed.types().get(ty),
        Some(UnitTypeKind::Function { move_only: false, parameters, return_type })
            if int(typed, *return_type)
                && matches!(parameters.as_slice(), [parameter]
                    if parameter.mode() == ParameterMode::Borrow && int(typed, parameter.ty()))
    )
}

impl ChainIndex {
    // Only materialized for an attempted third level. Index actual source,
    // typed calls, loan/contracts and captures once, not once per candidate.
    pub(super) fn new(
        files: &[&ParsedFile],
        names: &ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
    ) -> Self {
        let mut contracts: BTreeMap<_, Option<&UnitCallArgumentOwnershipContract>> =
            BTreeMap::new();
        for row in owned.call_argument_contracts() {
            insert_unique(&mut contracts, row.argument(), row);
        }
        let mut loans: BTreeMap<_, Option<&UnitLoanFact>> = BTreeMap::new();
        for row in owned.loans() {
            insert_unique(&mut loans, row.argument(), row);
        }
        let mut closures = BTreeMap::new();
        for row in owned.closures().into_iter().flatten() {
            insert_unique(&mut closures, row.expression(), *row);
        }
        let mut captures: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for row in owned.captures() {
            captures.entry(row.lambda()).or_default().push(*row);
        }
        let mut parents = BTreeMap::new();
        for source in names.names().index().source_units() {
            let Some(parsed) = files.get(source.id().index()).copied() else {
                continue;
            };
            if parsed.source_id() != source.source_id() {
                continue;
            }
            let mut lambdas: Vec<_> = parsed
                .ast()
                .expressions()
                .iter()
                .filter_map(|(expression, node)| {
                    matches!(node.payload(), Expression::Lambda { .. })
                        .then_some((UnitExpressionId::new(source.id(), expression), node.span()))
                })
                .collect();
            lambdas.sort_by_key(|(_, span)| (span.start(), std::cmp::Reverse(span.end())));
            let mut stack = Vec::<(UnitExpressionId, Span)>::new();
            for (id, span) in lambdas {
                while stack
                    .last()
                    .is_some_and(|(_, parent)| !strictly_contains(*parent, span))
                {
                    stack.pop();
                }
                parents.insert(id, stack.last().map(|(parent, _)| *parent));
                stack.push((id, span));
            }
        }
        let facts = EdgeFacts {
            contracts,
            loans,
            closures,
        };
        let mut edges = BTreeMap::new();
        for call in typed.calls() {
            let Some(parsed) = files.get(call.expression().source_unit().index()).copied() else {
                continue;
            };
            let Some((child, edge)) = Self::edge(parsed, names, typed, owned, call, &facts) else {
                continue;
            };
            insert_unique(&mut edges, child, edge);
        }
        Self {
            edges,
            parents,
            captures,
        }
    }

    fn edge(
        parsed: &ParsedFile,
        names: &ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
        call: &lang_frontend::type_checking::UnitCallDescriptor,
        facts: &EdgeFacts<'_>,
    ) -> Option<(UnitExpressionId, Edge)> {
        let id = call.expression();
        let UnitCallTarget::Declaration(target) = call.target() else {
            return None;
        };
        let decl = names.names().index().declarations().get(target.index())?;
        let source = names
            .names()
            .index()
            .source_units()
            .get(id.source_unit().index())?;
        let signature = typed.signatures().declaration(target)?.callable()?;
        let [formal] = signature.parameters() else {
            return None;
        };
        let [mapping] = call.arguments() else {
            return None;
        };
        if source.id() != id.source_unit()
            || source.source_id() != parsed.source_id()
            || decl.id() != target
            || decl.source_unit() != id.source_unit()
            || decl.kind() != SymbolKind::Function
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || !signature.type_parameters().is_empty()
            || !signature.has_body()
            || signature.result_source() != CallableResultSource::Owned
            || !int(typed, signature.return_type())
            || formal.symbol().is_none()
            || formal.mode() != ParameterMode::Borrow
            || !borrowed_int_callable(typed, formal.ty())
            || call.receiver().is_some()
            || !call.instance().type_arguments().is_empty()
            || !int(typed, call.return_type())
            || call.result_source() != CallableResultSource::Owned
            || owned.call_may_dispatch(id) != Some(true)
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.category() != ExpressionCategory::Temporary
            || mapping.mode() != ParameterMode::Borrow
            || mapping.parameter_type() != formal.ty()
            || mapping.crosses_thread()
        {
            return None;
        }
        let ast = parsed.ast();
        let node = ast.expressions().get(id.expression()).ok()?;
        let Expression::Call {
            callee, arguments, ..
        } = node.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let child_node = ast.expressions().get(argument.value).ok()?;
        let child = UnitExpressionId::new(id.source_unit(), argument.value);
        let Expression::Lambda {
            move_span: None,
            parameters,
            arrow_span: Some(_),
            ..
        } = child_node.payload()
        else {
            return None;
        };
        let [_] = parameters.as_slice() else {
            return None;
        };
        let contract = (*facts.contracts.get(&child)?)?;
        let loan = (*facts.loans.get(&child)?)?;
        if !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        ) || argument.named_prefix.is_some()
            || argument.mode_marker.is_some()
            || typed.expression_type(child) != Some(formal.ty())
            || !owned.call_argument_completed(child)
            || !facts
                .closures
                .get(&child)
                .and_then(|row| *row)
                .is_some_and(|closure| !closure.move_owned())
            || contract.call() != id
            || contract.argument() != child
            || contract.parameter_index() != 0
            || contract.parameter_type() != formal.ty()
            || contract.category() != ExpressionCategory::Temporary
            || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
            || contract.crosses_thread()
            || contract.argument_span() != child_node.span()
            || contract.call_span() != node.span()
            || contract.parameter_span() != Some(formal.span())
            || contract.loan_begin_span() != child_node.span()
            || loan.call() != id
            || loan.argument() != child
            || loan.target() != &UnitLoanTarget::Temporary(child)
            || loan.kind() != CheckedLoanKind::Shared
            || loan.begin_span() != child_node.span()
            || loan.end_span() != node.span()
            || loan.parameter_span() != Some(formal.span())
        {
            return None;
        }
        Some((
            child,
            Edge {
                target,
                call: id,
                span: node.span(),
            },
        ))
    }

    pub(super) fn admits(
        &self,
        parsed: &ParsedFile,
        names: &ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
        references: &BTreeMap<(usize, usize), UnitSymbolId>,
        [outer, middle, inner]: [UnitExpressionId; 3],
    ) -> bool {
        let checked = || {
            if outer.source_unit() != middle.source_unit()
                || middle.source_unit() != inner.source_unit()
                || self.parents.get(&outer) != Some(&None)
                || self.parents.get(&middle) != Some(&Some(outer))
                || self.parents.get(&inner) != Some(&Some(middle))
            {
                return None;
            }
            let a = self.edges.get(&outer)?.as_ref()?;
            let b = self.edges.get(&middle)?.as_ref()?;
            let c = self.edges.get(&inner)?.as_ref()?;
            let ast = parsed.ast();
            let outer_node = ast.expressions().get(outer.expression()).ok()?;
            let middle_node = ast.expressions().get(middle.expression()).ok()?;
            let inner_node = ast.expressions().get(inner.expression()).ok()?;
            if a.target != b.target
                || b.target != c.target
                || a.call == b.call
                || b.call == c.call
                || a.call == c.call
                || !strictly_contains(outer_node.span(), b.span)
                || !strictly_contains(middle_node.span(), c.span)
                || !strictly_contains(c.span, inner_node.span())
                || self.captures.contains_key(&outer)
            {
                return None;
            }
            let [held] = self.captures.get(&middle)?.as_slice() else {
                return None;
            };
            let [child] = self.captures.get(&inner)?.as_slice() else {
                return None;
            };
            let UnitClosureCaptureSource::Symbol(symbol) = held.source() else {
                return None;
            };
            let Expression::Lambda { parameters, .. } = outer_node.payload() else {
                return None;
            };
            let [formal_span] = parameters.as_slice() else {
                return None;
            };
            let source = names
                .names()
                .source_units()
                .get(symbol.source_unit().index())?;
            let formal = source.resolution().symbols().get(symbol.symbol().index())?;
            if symbol.source_unit() != outer.source_unit()
                || formal.id() != symbol.symbol()
                || formal.kind() != SymbolKind::LambdaParameter
                || formal.is_synthetic()
                || formal.span() != *formal_span
                || typed.body_symbol_types().get(&symbol) != Some(&held.ty())
                || !int(typed, held.ty())
                || child.source() != held.source()
                || child.ty() != held.ty()
                || held.reference_span() != child.reference_span()
                || !strictly_contains(inner_node.span(), child.reference_span())
                || references.get(&span_key(child.reference_span())) != Some(&symbol)
                || [held, child].iter().any(|row| {
                    row.mode() != ClosureCaptureMode::Shared
                        || row.effect() != ClosureCaptureEffect::Borrow
                        || row.borrow_kind() != Some(CheckedLoanKind::Shared)
                })
            {
                return None;
            }
            Some(())
        };
        checked().is_some()
    }
}
