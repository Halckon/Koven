//! Int expression proof for an untouched incoming Shared non-scalar formal.
use super::*;
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{OwnershipBindingKind, UnitDropPoint},
    parser::{FunctionBody, FunctionForm, IntegerLiteralKind, NameMarker, ParameterModeMarker},
    type_checking::{Copyability, UnitCallableTarget, UnitItemId},
};

impl Checker<'_, '_> {
    /// A concrete Shared incoming parameter may remain unused by an ordinary
    /// closed Int body, or by one checked Add with a second own Int formal.
    /// Neither proof permits reading or releasing the incoming Shared loan.
    pub(super) fn unused_shared_closed_scalar_signature(&self) -> bool {
        let inputs = self.inputs;
        let (Some(item), RefineBody::Expression(expression)) = (inputs.function_item, &inputs.body)
        else {
            return false;
        };
        let (formal, owned_scalar) = match (inputs.parameters.as_slice(), inputs.modes.as_slice()) {
            ([formal], [ParameterMode::Borrow]) => (formal, None),
            ([formal, scalar], [ParameterMode::Borrow, ParameterMode::Value]) => {
                (formal, Some(*scalar))
            }
            _ => return false,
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
        let (parameter, scalar_parameter) = match (parameters.as_slice(), owned_scalar) {
            ([parameter], None) => (parameter, None),
            ([parameter, scalar], Some(_)) => (parameter, Some(scalar)),
            _ => return false,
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
        let unused_string = self.string(ty);
        if inputs.typed.symbol_type(*formal) != Some(ty)
            || !(unused_unit || unused_string || self.closed_nonresource_class(ty))
        {
            return false;
        }
        let Ok(root) = ast.expressions().get(*expression) else {
            return false;
        };
        let span = root.span();
        let mut referenced = inputs
            .references
            .range((span.start(), 0)..=(span.end(), usize::MAX));
        if let Some(scalar) = owned_scalar {
            // The only additional shape is an unused Shared concrete nonresource
            // class followed by an explicit own Int used once as the left operand
            // of the actual checked addition. The Shared owner cannot be read.
            let Some(scalar_parameter) = scalar_parameter else {
                return false;
            };
            let NameMarker::Present(scalar_marker) = scalar_parameter.name else {
                return false;
            };
            let Some(scalar_symbol) = source.resolution().symbols().get(scalar.symbol().index())
            else {
                return false;
            };
            let Some(signature) = inputs
                .typed
                .signatures()
                .declaration(declaration)
                .and_then(|row| row.callable())
            else {
                return false;
            };
            let [borrowed_formal, owned_formal] = signature.parameters() else {
                return false;
            };
            if !self.closed_nonresource_class(ty)
                || scalar == *formal
                || scalar.source_unit() != inputs.source_unit
                || scalar_symbol.id() != scalar.symbol()
                || scalar_symbol.kind() != SymbolKind::ValueParameter
                || scalar_symbol.span() != scalar_marker
                || scalar_symbol.is_synthetic()
                || !matches!(
                    scalar_parameter.mode_marker,
                    Some(ParameterModeMarker::Own(_))
                )
                || inputs.typed.symbol_type(scalar) != Some(inputs.return_type)
                || self.symbol_type(scalar) != Some(inputs.return_type)
                || inputs.typed.copyability(inputs.return_type) != Copyability::Copyable
                || inputs.owned.binding_kind(scalar) != Some(OwnershipBindingKind::Owned)
                || signature.return_type() != inputs.return_type
                || borrowed_formal.symbol() != Some(*formal)
                || borrowed_formal.mode() != ParameterMode::Borrow
                || borrowed_formal.ty() != ty
                || owned_formal.symbol() != Some(scalar)
                || owned_formal.mode() != ParameterMode::Value
                || owned_formal.ty() != inputs.return_type
            {
                return false;
            }
            let Expression::Binary {
                left,
                operator: BinaryOperator::Add,
                right,
                ..
            } = *root.payload()
            else {
                return false;
            };
            let (Ok(left_node), Ok(right_node)) =
                (ast.expressions().get(left), ast.expressions().get(right))
            else {
                return false;
            };
            let left_span = left_node.span();
            if !matches!(left_node.payload(), Expression::Name)
                || !matches!(
                    right_node.payload(),
                    Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                )
                || self.reference(left) != Some(scalar)
                || !matches!(self.references_at(left_span), [row] if row.target() == &UnitReferenceTarget::Symbol(scalar))
                || referenced.next() != Some((&(left_span.start(), left_span.end()), &scalar))
                || referenced.next().is_some()
            {
                return false;
            }
        } else if referenced.next().is_some() {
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
            && self.closed_int_body(
                *expression,
                owned_scalar.is_none() && (unused_unit || unused_string),
                owned_scalar.is_none() && unused_unit,
                owned_scalar,
            )
    }

    /// The ordinary scalar builder still checks and emits every arithmetic
    /// operation (including its process-fatal failure edge). Only an untouched
    /// Shared Unit or String formal may admit a top-level literal If with
    /// two closed Int tails. Only unused Shared Unit also admits the exact
    /// pure Int-literal equality (up to two checked Adds on its left) or one
    /// authenticated effectful Boolean call
    /// and two Int-literal tails. The checked-Add pair reads only its own scalar;
    /// no Shared reads or new custody are authorized.
    fn closed_int_body(
        &self,
        root: ExpressionId,
        allow_literal_if: bool,
        allow_unit_computed_if: bool,
        owned_scalar: Option<UnitSymbolId>,
    ) -> bool {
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
        let closed_expression = |expression, expected, permit_call| {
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
                && (permit_call || inputs.typed.call(id).is_none())
                && !index.r05_typed_effect_present(inputs.typed, id)
                && !index.r06_projection_present(inputs.typed, id)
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
                || !closed_expression(expression, inputs.return_type, false)
            {
                return false;
            }
            match *node.payload() {
                Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed)) => {}
                Expression::Name
                    if owned_scalar
                        .is_some_and(|scalar| self.reference(expression) == Some(scalar)) => {}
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
                } if allow_literal_if && expression == root => {
                    let Ok(condition_node) = ast.expressions().get(condition) else {
                        return false;
                    };
                    let Some(boolean) = inputs.typed.types().builtin(BuiltinType::Boolean) else {
                        return false;
                    };
                    if !seen.insert(condition.index())
                        || !closed_expression(
                            condition,
                            boolean,
                            allow_unit_computed_if
                                && matches!(condition_node.payload(), Expression::Call { .. }),
                        )
                        || inputs.typed.ordinary_boolean_outcomes(self.id(condition))
                            != (true, true)
                    {
                        return false;
                    }
                    let computed = match *condition_node.payload() {
                        Expression::Literal(LiteralKind::Boolean(value))
                            if inputs.typed.syntactic_if_outcomes(id) == (value, !value) =>
                        {
                            false
                        }
                        Expression::Binary {
                            left,
                            operator: BinaryOperator::Equal,
                            right,
                            ..
                        } if allow_unit_computed_if
                            && inputs.typed.syntactic_if_outcomes(id) == (true, true)
                            && points_empty(UnitDropPoint::AfterBinaryOperands(
                                self.id(condition),
                            )) =>
                        {
                            let condition_span = condition_node.span();
                            // At most two checked Adds on the left spine. Each
                            // right operand and the final left operand must be
                            // an authored Int literal. A third Add, nested right
                            // subtree, name, call or other operator stays out.
                            let mut literals = vec![(right, condition_span)];
                            let mut cursor = left;
                            let mut parent = condition_span;
                            for _ in 0..2 {
                                let Ok(node) = ast.expressions().get(cursor) else {
                                    return false;
                                };
                                let Expression::Binary {
                                    left: add_left,
                                    operator: BinaryOperator::Add,
                                    right: add_right,
                                    ..
                                } = *node.payload()
                                else {
                                    break;
                                };
                                let add_span = node.span();
                                if !seen.insert(cursor.index())
                                    || !closed_expression(cursor, inputs.return_type, false)
                                    || add_span.start() < parent.start()
                                    || add_span.end() > parent.end()
                                    || !points_empty(UnitDropPoint::AfterBinaryOperands(
                                        self.id(cursor),
                                    ))
                                {
                                    return false;
                                }
                                literals.push((add_right, add_span));
                                cursor = add_left;
                                parent = add_span;
                            }
                            literals.push((cursor, parent));
                            for (operand, parent) in literals {
                                let Ok(operand_node) = ast.expressions().get(operand) else {
                                    return false;
                                };
                                let operand_span = operand_node.span();
                                if !seen.insert(operand.index())
                                    || !matches!(
                                        operand_node.payload(),
                                        Expression::Literal(LiteralKind::Integer(
                                            IntegerLiteralKind::Unsuffixed
                                        ))
                                    )
                                    || !closed_expression(operand, inputs.return_type, false)
                                    || operand_span.start() < parent.start()
                                    || operand_span.end() > parent.end()
                                {
                                    return false;
                                }
                            }
                            true
                        }
                        Expression::Call { .. }
                            if allow_unit_computed_if
                                && inputs.typed.syntactic_if_outcomes(id) == (true, true)
                                && self
                                    .closed_unused_unit_static_output_condition(condition)
                                    .is_some() =>
                        {
                            true
                        }
                        _ => return false,
                    };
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
                            || (computed
                                && !matches!(
                                    tail_node.payload(),
                                    Expression::Literal(LiteralKind::Integer(
                                        IntegerLiteralKind::Unsuffixed
                                    ))
                                ))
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
