//! Closed Int expression proof for an untouched incoming Shared non-scalar formal.
use super::*;
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{OwnershipBindingKind, UnitDropPoint},
    parser::{FunctionBody, FunctionForm, IntegerLiteralKind, NameMarker, ParameterModeMarker},
    type_checking::{Copyability, UnitCallableTarget, UnitItemId},
};

impl Checker<'_, '_> {
    /// A single concrete Shared incoming parameter may remain unused by an
    /// ordinary closed Int arithmetic body. No authority is granted to read the
    /// parameter, to release it, or to widen other non-scalar signatures.
    pub(super) fn unused_shared_closed_scalar_signature(&self) -> bool {
        let inputs = self.inputs;
        let (Some(item), [formal], [ParameterMode::Borrow], RefineBody::Expression(expression)) = (
            inputs.function_item,
            inputs.parameters.as_slice(),
            inputs.modes.as_slice(),
            &inputs.body,
        ) else {
            return false;
        };
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || inputs.owned.binding_kind(*formal) != Some(OwnershipBindingKind::Shared)
            || formal.source_unit() != inputs.source_unit
            || !matches!(
                inputs.typed.types().get(inputs.return_type),
                Some(UnitTypeKind::Builtin(BuiltinType::Int))
            )
        {
            return false;
        }
        let Some(key) = inputs.source_plan.source(inputs.source_token) else {
            return false;
        };
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return false;
        };
        if key.is_specialized() || key.deinit_owner().is_some() {
            return false;
        }
        let Some(selected) = inputs
            .names
            .names()
            .index()
            .declarations()
            .get(declaration.index())
        else {
            return false;
        };
        if selected.id() != declaration
            || selected.source_unit() != inputs.source_unit
            || selected.root() != item
            || selected.kind() != SymbolKind::Function
        {
            return false;
        }
        let ast = inputs.parsed.ast();
        let Ok(function) = ast.items().get(item) else {
            return false;
        };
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
            return false;
        };
        let [parameter] = parameters.as_slice() else {
            return false;
        };
        let NameMarker::Present(marker) = parameter.name else {
            return false;
        };
        if !type_parameters.is_empty()
            || actual != expression
            || !matches!(
                parameter.mode_marker,
                None | Some(ParameterModeMarker::Borrow(_))
            )
        {
            return false;
        }
        let Some(source) = inputs
            .names
            .names()
            .source_units()
            .get(inputs.source_unit.index())
        else {
            return false;
        };
        let Some(symbol) = source.resolution().symbols().get(formal.symbol().index()) else {
            return false;
        };
        if symbol.id() != formal.symbol()
            || symbol.kind() != SymbolKind::ValueParameter
            || symbol.span() != marker
            || symbol.is_synthetic()
        {
            return false;
        }
        let Some(ty) = self.symbol_type(*formal) else {
            return false;
        };
        // Unit already has an ordinary incoming Shared loan in the physical ABI.
        // Only the unused, source-qualified closed-body proof is missing; no
        // read, drop, loan-end or erasure of that incoming formal is authorized.
        let unused_unit = self.unit(ty) && inputs.typed.copyability(ty) == Copyability::Copyable;
        if inputs.typed.symbol_type(*formal) != Some(ty)
            || !(unused_unit || self.string(ty) || self.closed_nonresource_class(ty))
        {
            return false;
        }
        let Ok(root) = ast.expressions().get(*expression) else {
            return false;
        };
        let span = root.span();
        if inputs
            .references
            .range((span.start(), 0)..=(span.end(), usize::MAX))
            .next()
            .is_some()
        {
            return false;
        }
        // Reuse shared scoped / exact-point indices rather than scanning the
        // whole compilation unit once per eligible function.
        let Some(index) = inputs.drop_index else {
            return false;
        };
        let facts = inputs.owned.drops();
        let end_rows = inputs.owned.direct_call_loan_ends();
        let entry = UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item));
        index
            .candidates(inputs.names, inputs.source_unit, function.span(), facts)
            .is_some_and(|rows| rows.is_empty())
            && index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    function.span(),
                    inputs.owned.conditional_receiver_drops(),
                )
                .is_some_and(|rows| rows.is_empty())
            && index.emission_rows(entry, facts).is_empty()
            && index.direct_call_end_rows(entry, end_rows).is_empty()
            && self.closed_int_body(*expression, unused_unit)
    }

    /// The ordinary scalar builder still checks and emits every arithmetic
    /// operation (including its process-fatal failure edge). Only an untouched
    /// Shared Unit formal may additionally admit a top-level literal If with
    /// two closed Int tails. No reads, calls or new custody are authorized.
    fn closed_int_body(&self, root: ExpressionId, allow_unit_if: bool) -> bool {
        let inputs = self.inputs;
        let Some(index) = inputs.drop_index else {
            return false;
        };
        let ast = inputs.parsed.ast();
        let Ok(root_node) = ast.expressions().get(root) else {
            return false;
        };
        let scope = root_node.span();
        if inputs.typed.copyability(inputs.return_type) != Copyability::Copyable {
            return false;
        }
        let mut pending = vec![root];
        let mut seen = std::collections::BTreeSet::new();
        let points_empty = |point| {
            index.emission_rows(point, inputs.owned.drops()).is_empty()
                && index
                    .direct_call_end_rows(point, inputs.owned.direct_call_loan_ends())
                    .is_empty()
        };
        let closed_expression = |expression, expected| {
            let Ok(node) = ast.expressions().get(expression) else {
                return false;
            };
            let span = node.span();
            let id = self.id(expression);
            span.source_id() == scope.source_id()
                && span.start() >= scope.start()
                && span.end() <= scope.end()
                && inputs.typed.expression_type(id) == Some(expected)
                && inputs.typed.expression_falls_through(id) == Some(true)
                && inputs.typed.call(id).is_none()
                && inputs.typed.ownership_primitive(id).is_none()
                && inputs.typed.construction(id).is_none()
                && inputs.typed.aggregate_projection(id).is_none()
                && inputs.typed.result_propagation(id).is_none()
                && index.call_loan_count(id, inputs.owned.loans()) == 0
                && index.direct_call_end_count(id, inputs.owned.direct_call_loan_ends()) == 0
                && points_empty(UnitDropPoint::AfterExpression(id))
        };
        while let Some(expression) = pending.pop() {
            let Ok(node) = ast.expressions().get(expression) else {
                return false;
            };
            let id = self.id(expression);
            if !seen.insert(expression.index())
                || !closed_expression(expression, inputs.return_type)
            {
                return false;
            }
            match *node.payload() {
                Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed)) => {}
                Expression::Group { expression } => pending.push(expression),
                Expression::Binary {
                    left,
                    operator,
                    right,
                    ..
                } if crate::ssa::closure::integer::checked_operator(operator).is_some()
                    && points_empty(UnitDropPoint::AfterBinaryOperands(id)) =>
                {
                    pending.extend([right, left]);
                }
                Expression::If {
                    condition,
                    then_branch,
                    else_branch: Some(else_branch),
                    ..
                } if allow_unit_if && expression == root => {
                    let Ok(condition_node) = ast.expressions().get(condition) else {
                        return false;
                    };
                    let Expression::Literal(LiteralKind::Boolean(value)) =
                        *condition_node.payload()
                    else {
                        return false;
                    };
                    let Some(boolean) = inputs.typed.types().builtin(BuiltinType::Boolean) else {
                        return false;
                    };
                    if !seen.insert(condition.index())
                        || !closed_expression(condition, boolean)
                        || inputs.typed.syntactic_if_outcomes(id) != (value, !value)
                        || inputs.typed.ordinary_boolean_outcomes(self.id(condition))
                            != (true, true)
                    {
                        return false;
                    }
                    // Keep the normal If builder and its structural edges.
                    // Both actual expression tails must independently satisfy
                    // the same closed checked-Int proof, even the unselected one.
                    for (branch, statement) in [then_branch, else_branch].into_iter().enumerate() {
                        let Ok(statement_node) = ast.statements().get(statement) else {
                            return false;
                        };
                        let Statement::Expression { expression: tail } = *statement_node.payload()
                        else {
                            return false;
                        };
                        let Ok(tail_node) = ast.expressions().get(tail) else {
                            return false;
                        };
                        if statement_node.span() != tail_node.span()
                            || inputs.statement_falls_through(statement) != Some(true)
                            || !points_empty(UnitDropPoint::AfterStatement(UnitStatementId::new(
                                inputs.source_unit,
                                statement,
                            )))
                            || !points_empty(UnitDropPoint::BranchEntry {
                                control: id,
                                branch,
                            })
                            || !points_empty(UnitDropPoint::BranchExit {
                                control: id,
                                branch,
                            })
                        {
                            return false;
                        }
                        pending.push(tail);
                    }
                }
                _ => return false,
            }
        }
        true
    }
}
