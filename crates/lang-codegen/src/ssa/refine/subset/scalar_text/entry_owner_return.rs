//! Narrow direct-entry retirement proofs for two ordinary existing emitters.
use super::super::source_function_identity::source_function_item;
use super::*;
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{OwnershipBindingKind, UnitDropFact, UnitDropPoint, UnitDropTarget},
    parser::{FunctionBody, FunctionForm, NameMarker, ParameterModeMarker},
    source::Span,
    type_checking::{
        CallableResultSource, Copyability, ExpressionCategory, UnitCallableTarget, UnitItemId,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DropView {
    point: UnitDropPoint,
    target: UnitDropTarget,
    origin: Span,
    conditional: bool,
}

impl DropView {
    fn exact(point: UnitDropPoint, target: UnitDropTarget, origin: Span) -> Self {
        Self {
            point,
            target,
            origin,
            conditional: false,
        }
    }
}

impl From<&UnitDropFact> for DropView {
    fn from(fact: &UnitDropFact) -> Self {
        Self {
            point: fact.point(),
            target: fact.target(),
            origin: fact.value_origin(),
            conditional: fact.is_conditional_temporary(),
        }
    }
}

#[derive(Clone, Copy)]
struct Formal {
    symbol: UnitSymbolId,
    ty: UnitTypeId,
    marker: Span,
}

struct EntryBody {
    formals: Vec<Formal>,
    expression: ExpressionId,
    scope: Span,
    point: UnitDropPoint,
}

fn exact_mode(
    expected: ParameterMode,
    checked: ParameterMode,
    binding: Option<OwnershipBindingKind>,
) -> bool {
    expected == checked
        && matches!(
            (expected, binding),
            (ParameterMode::Value, Some(OwnershipBindingKind::Owned))
                | (ParameterMode::Borrow, Some(OwnershipBindingKind::Shared))
        )
}

fn exact_rows(actual: impl Iterator<Item = DropView>, expected: &[DropView]) -> bool {
    // Equality includes order, cardinality, point, owner identity, origin and
    // conditional bit. The expected rows come from distinct checked formals
    // or the single actual literal, never a sorted collection of drops.
    actual.eq(expected.iter().copied())
}

// Exact point checks complement the scope index, whose origin is supplied by
// the ownership fact. A row claiming an unrelated value origin must not hide
// at an actual expression emission point.
fn expression_rows_match(
    id: UnitExpressionId,
    binary: &[DropView],
    mut check: impl FnMut(UnitDropPoint, &[DropView]) -> bool,
) -> bool {
    [
        UnitDropPoint::AfterExpression(id),
        UnitDropPoint::ControlTransfer(id),
        UnitDropPoint::CallReturn(id),
        UnitDropPoint::LambdaEntry(id),
        UnitDropPoint::BeforeReplacement(id),
        UnitDropPoint::AfterReplacement(id),
        UnitDropPoint::AfterBinaryOperands(id),
    ]
    .into_iter()
    .all(|point| {
        let expected = if point == UnitDropPoint::AfterBinaryOperands(id) {
            binary
        } else {
            &[]
        };
        check(point, expected)
    })
}

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn two_unused_owned_parameter_identity(&self) -> bool {
        self.checked_two_unused_owned_parameter_identity().is_some()
    }

    fn checked_two_unused_owned_parameter_identity(&self) -> Option<()> {
        let inputs = self.inputs;
        let entry = self.ordinary_entry_body(&[ParameterMode::Value; 3])?;
        let [a, b, value] = entry.formals.as_slice() else {
            return None;
        };
        if !self.closed_nonresource_class(inputs.return_type)
            || inputs.typed.copyability(inputs.return_type) != Copyability::MoveOnly
            || !entry.formals.iter().all(|p| p.ty == inputs.return_type)
            || self.exact_entry_name(entry.expression, *value).is_none()
            || !self.entry_expression_facts(entry.expression, &[])
        {
            return None;
        }
        let rows = self.checked_entry_rows(
            entry.point,
            &[
                DropView::exact(entry.point, UnitDropTarget::Named(b.symbol), b.marker),
                DropView::exact(entry.point, UnitDropTarget::Named(a.symbol), a.marker),
            ],
        )?;
        self.entry_scope_rows(entry.scope, &rows).then_some(())
    }

    pub(in crate::ssa::refine::subset) fn unrelated_owned_string_concat(&self) -> bool {
        self.checked_unrelated_owned_string_concat().is_some()
    }

    fn checked_unrelated_owned_string_concat(&self) -> Option<()> {
        let inputs = self.inputs;
        let entry = self.ordinary_entry_body(&[ParameterMode::Value, ParameterMode::Borrow])?;
        let [unused, text] = entry.formals.as_slice() else {
            return None;
        };
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        let ast = inputs.parsed.ast().expressions();
        let Expression::Binary {
            left,
            operator: BinaryOperator::Add,
            right,
            ..
        } = ast.get(entry.expression).ok()?.payload()
        else {
            return None;
        };
        let literal = ast.get(*right).ok()?;
        let binary = UnitDropPoint::AfterBinaryOperands(self.id(entry.expression));
        let rhs_drop = [DropView::exact(
            binary,
            UnitDropTarget::Temporary(self.id(*right)),
            literal.span(),
        )];
        if inputs.return_type != string
            || inputs.typed.copyability(string) != Copyability::MoveOnly
            || unused.ty != string
            || text.ty != string
            || self.exact_entry_name(*left, *text).is_none()
            || !self.borrowed_string_name(*left)
            || !matches!(literal.payload(), Expression::String { parts } if parts.iter().all(|p| matches!(p, StringPart::Text(_))))
            || inputs.typed.expression_category(self.id(entry.expression))
                != Some(ExpressionCategory::Temporary)
            || inputs.typed.expression_category(self.id(*right))
                != Some(ExpressionCategory::Temporary)
            || ![entry.expression, *left, *right].into_iter().all(|e| {
                inputs.typed.expression_type(self.id(e)) == Some(string)
                    && self.entry_expression_facts(
                        e,
                        if e == entry.expression {
                            &rhs_drop
                        } else {
                            &[]
                        },
                    )
            })
        {
            return None;
        }
        let span = ast.get(entry.expression).ok()?.span();
        let left_span = ast.get(*left).ok()?.span();
        if !inputs
            .references
            .range((span.start(), 0)..=(span.end(), usize::MAX))
            .map(|(position, symbol)| (*position, *symbol))
            .eq([((left_span.start(), left_span.end()), text.symbol)])
        {
            return None;
        }
        let mut rows = self.checked_entry_rows(
            entry.point,
            &[DropView::exact(
                entry.point,
                UnitDropTarget::Named(unused.symbol),
                unused.marker,
            )],
        )?;
        rows.extend(self.checked_entry_rows(binary, &rhs_drop)?);
        self.entry_scope_rows(entry.scope, &rows).then_some(())
    }

    fn ordinary_entry_body(&self, modes: &[ParameterMode]) -> Option<EntryBody> {
        let inputs = self.inputs;
        let RefineBody::Expression(expression) = inputs.body else {
            return None;
        };
        let item = inputs.function_item?;
        if inputs.receiver.is_some()
            || inputs.function_owner.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || inputs.modes.as_slice() != modes
            || inputs.parameters.len() != modes.len()
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return None;
        };
        if key.is_specialized() || key.deinit_owner().is_some() {
            return None;
        }
        let names = inputs.names.names();
        let record = names.index().declarations().get(declaration.index())?;
        let source = names.source_units().get(inputs.source_unit.index())?;
        let indexed = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        if record.id() != declaration
            || record.source_unit() != inputs.source_unit
            || record.kind() != SymbolKind::Function
            || source.source_unit() != inputs.source_unit
            || indexed.id() != inputs.source_unit
            || indexed.source_id() != inputs.parsed.source_id()
            || source_function_item(
                inputs.parsed,
                record.root(),
                record.name_span(),
                item,
                &inputs.body,
            )?
        {
            return None;
        }
        let function = inputs.parsed.ast().items().get(item).ok()?;
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    body:
                        FunctionBody::Expression {
                            expression: actual, ..
                        },
                    ..
                },
            ..
        } = function.payload()
        else {
            return None;
        };
        let signature = inputs
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        if *actual != expression
            || !type_parameters.is_empty()
            || !signature.has_body()
            || signature.target() != key.target()
            || signature.name_span() != record.name_span()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || !signature.type_parameters().is_empty()
            || signature.return_type() != inputs.return_type
            || signature.result_source() != CallableResultSource::Owned
            || inputs.typed.expression_type(self.id(expression)) != Some(inputs.return_type)
            || parameters.len() != modes.len()
            || signature.parameters().len() != modes.len()
        {
            return None;
        }
        let mut formals = Vec::with_capacity(modes.len());
        for ((&symbol, &mode), (syntax, checked)) in inputs
            .parameters
            .iter()
            .zip(modes)
            .zip(parameters.iter().zip(signature.parameters()))
        {
            let NameMarker::Present(marker) = syntax.name else {
                return None;
            };
            let local = source.resolution().symbols().get(symbol.symbol().index())?;
            let ty = self.symbol_type(symbol)?;
            if symbol.source_unit() != inputs.source_unit
                || formals.iter().any(|p: &Formal| p.symbol == symbol)
                || local.id() != symbol.symbol()
                || local.kind() != SymbolKind::ValueParameter
                || local.span() != marker
                || marker.source_id() != indexed.source_id()
                || local.is_synthetic()
                || !matches!(
                    (mode, syntax.mode_marker),
                    (ParameterMode::Value, Some(ParameterModeMarker::Own(_)))
                        | (
                            ParameterMode::Borrow,
                            None | Some(ParameterModeMarker::Borrow(_))
                        )
                )
                || checked.symbol() != Some(symbol)
                || !exact_mode(mode, checked.mode(), inputs.owned.binding_kind(symbol))
                || checked.ty() != ty
                || inputs.typed.symbol_type(symbol) != Some(ty)
            {
                return None;
            }
            formals.push(Formal { symbol, ty, marker });
        }
        let scope = function.span();
        let body = inputs
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .ok()?
            .span();
        if scope.source_id() != indexed.source_id()
            || body.source_id() != scope.source_id()
            || body.start() < scope.start()
            || body.end() > scope.end()
            || !formals
                .iter()
                .all(|p| p.marker.start() >= scope.start() && p.marker.end() <= body.start())
        {
            return None;
        }
        Some(EntryBody {
            formals,
            expression,
            scope,
            point: UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item)),
        })
    }

    fn exact_entry_name(&self, expression: ExpressionId, formal: Formal) -> Option<()> {
        let inputs = self.inputs;
        let node = inputs.parsed.ast().expressions().get(expression).ok()?;
        let span = node.span();
        (matches!(node.payload(), Expression::Name)
            && span.source_id() == formal.marker.source_id()
            && inputs.typed.expression_category(self.id(expression))
                == Some(ExpressionCategory::Place)
            && inputs.typed.expression_type(self.id(expression)) == Some(formal.ty)
            && self.reference(expression) == Some(formal.symbol)
            && matches!(self.references_at(span),
                    [row] if row.target() == &UnitReferenceTarget::Symbol(formal.symbol)))
        .then_some(())
    }

    fn entry_expression_facts(&self, expression: ExpressionId, binary: &[DropView]) -> bool {
        let inputs = self.inputs;
        let id = self.id(expression);
        let Some(index) = inputs.drop_index else {
            return false;
        };
        inputs.typed.expression_falls_through(id) == Some(true)
            && inputs.typed.call(id).is_none()
            && inputs.typed.ownership_primitive(id).is_none()
            && inputs.typed.construction(id).is_none()
            && inputs.typed.aggregate_projection(id).is_none()
            && inputs.typed.result_propagation(id).is_none()
            && index.call_loan_count(id, inputs.owned.loans()) == 0
            && index.direct_call_end_count(id, inputs.owned.direct_call_loan_ends()) == 0
            && expression_rows_match(id, binary, |point, expected| {
                self.checked_entry_rows(point, expected).is_some()
            })
    }

    fn checked_entry_rows(
        &self,
        point: UnitDropPoint,
        expected: &[DropView],
    ) -> Option<Vec<usize>> {
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        let facts = inputs.owned.drops();
        let rows = index.emission_rows(point, facts);
        if rows.len() != expected.len()
            || index
                .first_conditional_emission(point, inputs.owned.conditional_receiver_drops())
                .is_some()
            || !index
                .direct_call_end_rows(point, inputs.owned.direct_call_loan_ends())
                .is_empty()
            || !index
                .binding_end_rows(point, inputs.owned.borrow_results().ends())
                .is_empty()
        {
            return None;
        }
        // Do not skip an absent indexed row, even if surviving rows happen to
        // match the expected owner set.
        let actual = rows
            .iter()
            .map(|&row| facts.get(row).map(DropView::from))
            .collect::<Option<Vec<_>>>()?;
        exact_rows(actual.into_iter(), expected).then(|| rows.to_vec())
    }

    fn entry_scope_rows(&self, scope: Span, expected: &[usize]) -> bool {
        let inputs = self.inputs;
        let Some(index) = inputs.drop_index else {
            return false;
        };
        index
            .candidates(
                inputs.names,
                inputs.source_unit,
                scope,
                inputs.owned.drops(),
            )
            .is_some_and(|rows| {
                rows.len() == expected.len() && expected.iter().all(|row| rows.contains(row))
            })
            && index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    scope,
                    inputs.owned.conditional_receiver_drops(),
                )
                .is_some_and(|rows| rows.is_empty())
    }
}

#[cfg(test)]
mod tests;
