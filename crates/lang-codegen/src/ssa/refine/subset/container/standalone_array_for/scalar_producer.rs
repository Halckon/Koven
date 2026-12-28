//! Existing closed scalar producer, and one bounded ordinary no-arg relay.
//! No transitive purity inference or recursive callable traversal.
use super::*;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{DeclarationId, ScopeKind, SymbolKind, UnitReferenceTarget},
    type_checking::UnitItemId,
};

impl Checker<'_, '_> {
    /// A computed Value operand can use ordinary dispatch only when it is a
    /// closed scalar producer: return a literal, optionally after one
    /// independently checked static output. No general call-effect inference.
    pub(super) fn closed_array_scalar_producer(
        &self,
        id: UnitExpressionId,
        ty: UnitTypeId,
    ) -> Option<()> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(id.expression()).ok()?.payload()
        else {
            return None;
        };
        if !arguments.is_empty()
            || !type_arguments.is_empty()
            || !matches!(
                ast.expressions().get(*callee).ok()?.payload(),
                Expression::Name
            )
            || !self.standalone_array_owned_call(id, ty, 0)
            || self.copyability_of(ty) != Copyability::Copyable
        {
            return None;
        }
        let UnitCallTarget::Declaration(target) = inputs.typed.call(id)?.target() else {
            return None;
        };
        let declared = inputs
            .names
            .names()
            .index()
            .declarations()
            .get(target.index())?;
        if declared.id() != target || declared.source_unit() != id.source_unit() {
            return None;
        }
        let Item::Function {
            extension_receiver: None,
            parameters,
            type_parameters,
            form: FunctionForm::Explicit { body, .. },
            ..
        } = ast.items().get(declared.root()).ok()?.payload()
        else {
            return None;
        };
        if !parameters.is_empty() || !type_parameters.is_empty() {
            return None;
        }
        let literal = match body {
            FunctionBody::Absent => return None,
            FunctionBody::Expression { expression, .. } => *expression,
            FunctionBody::Block(block) => {
                let Statement::Block { elements } = ast.statements().get(*block).ok()?.payload()
                else {
                    return None;
                };
                let terminal = match elements.as_slice() {
                    [terminal] => terminal,
                    [effect, terminal] => {
                        let Statement::Expression { expression } =
                            ast.statements().get(*effect).ok()?.payload()
                        else {
                            return None;
                        };
                        crate::ssa::refine::nullable_when::static_output(
                            inputs,
                            *expression,
                            Some(UnitStatementId::new(inputs.source_unit, *effect)),
                        )?;
                        terminal
                    }
                    _ => return None,
                };
                let Statement::Expression { expression } =
                    ast.statements().get(*terminal).ok()?.payload()
                else {
                    return None;
                };
                let Expression::Return {
                    value: Some(value), ..
                } = ast.expressions().get(*expression).ok()?.payload()
                else {
                    return None;
                };
                *value
            }
        };
        if matches!(
            ast.expressions().get(literal).ok()?.payload(),
            Expression::Call { .. }
        ) {
            return matches!(body, FunctionBody::Expression { .. })
                .then_some(())
                .and_then(|()| self.nested_array_literal_producer(id, target, literal, ty));
        }
        if !matches!(
            ast.expressions().get(literal).ok()?.payload(),
            Expression::Literal(LiteralKind::Integer(_) | LiteralKind::Boolean(_))
        ) || self.expression_type_of(self.id(literal)) != Some(ty)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let ends = inputs.owned.direct_call_loan_ends();
        (index.call_loan_count(id, inputs.owned.loans()) == 0
            && index.direct_call_end_count(id, ends) == 0
            && index
                .emission_rows(UnitDropPoint::CallReturn(id), inputs.owned.drops())
                .is_empty())
        .then_some(())
    }

    fn nested_array_literal_producer(
        &self,
        operand: UnitExpressionId,
        producer: DeclarationId,
        nested: ExpressionId,
        ty: UnitTypeId,
    ) -> Option<()> {
        let inputs = self.inputs;
        if self.kind(ty) != Some(&UnitTypeKind::Builtin(BuiltinType::Int)) {
            return None;
        }
        let UnitCallableTarget::Declaration(owner) =
            inputs.source_plan.source(inputs.source_token)?.target()
        else {
            return None;
        };
        let names = inputs.names.names();
        let owner_row = names.index().declarations().get(owner.index())?;
        if !self.relay_top_level(owner)?
            || owner_row.id() != owner
            || owner_row.source_unit() != inputs.source_unit
            || owner_row.kind() != SymbolKind::Function
            || super::super::super::source_function_identity::source_function_item(
                inputs.parsed,
                owner_row.root(),
                owner_row.name_span(),
                inputs.function_item?,
                &inputs.body,
            )?
        {
            return None;
        }
        let producer_token = inputs.source_plan.checked_registered_direct_source(
            owner,
            inputs.source_token,
            operand,
            producer,
        )?;
        let nested_id = self.id(nested);
        let leaf_desc = inputs.typed.call(nested_id)?;
        let UnitCallTarget::Declaration(leaf) = leaf_desc.target() else {
            return None;
        };
        if leaf == owner || leaf == producer || owner == producer {
            return None;
        }
        let leaf_token = inputs.source_plan.checked_registered_direct_source(
            producer,
            producer_token,
            nested_id,
            leaf,
        )?;
        if ![producer_token, leaf_token].into_iter().all(|token| {
            inputs
                .source_plan
                .source(token)
                .is_some_and(|key| inputs.function_ids.contains_key(key))
        }) {
            return None;
        }
        let ast = inputs.parsed.ast();
        for (id, target) in [(operand, producer), (nested_id, leaf)] {
            let row = ast.expressions().get(id.expression()).ok()?;
            let Expression::Call {
                callee,
                arguments,
                type_arguments,
                ..
            } = row.payload()
            else {
                return None;
            };
            let callee = ast.expressions().get(*callee).ok()?;
            let desc = inputs.typed.call(id)?;
            let declared = names.index().declarations().get(target.index())?;
            let signature = inputs.typed.signatures().declaration(target)?.callable()?;
            if !arguments.is_empty()
                || !type_arguments.is_empty()
                || !matches!(callee.payload(), Expression::Name)
                || !matches!(names.references_at(inputs.source_unit,callee.span()),[reference] if reference.target()==&UnitReferenceTarget::Declaration(target))
                || !self.relay_top_level(target)?
                || declared.id() != target
                || declared.source_unit() != inputs.source_unit
                || declared.kind() != SymbolKind::Function
                || signature.target() != UnitCallableTarget::Declaration(target)
                || !signature.has_body()
                || signature.receiver().is_some()
                || signature.extension_receiver_symbol().is_some()
                || !signature.parameters().is_empty()
                || !signature.type_parameters().is_empty()
                || signature.result_source() != CallableResultSource::Owned
                || self.c(signature.return_type()) != ty
                || desc.target() != UnitCallTarget::Declaration(target)
                || desc.receiver().is_some()
                || desc.aborts()
                || !desc.arguments().is_empty()
                || !desc.instance().type_arguments().is_empty()
                || desc.result_source() != CallableResultSource::Owned
                || desc.borrow_return().is_some()
                || self.c(desc.return_type()) != ty
                || self.expression_type_of(id) != Some(ty)
                || inputs.typed.expression_category(id) != Some(ExpressionCategory::Temporary)
                || inputs.typed.expression_falls_through(id) != Some(true)
                || !inputs.owned.call_site_was_entered(id)
                || inputs.owned.call_may_dispatch(id) != Some(true)
                || !self.no_scalar_relay_call_facts(id)?
            {
                return None;
            }
        }
        // Exactly the registered direct producer expression and one distinct
        // ordinary literal leaf. Never recursively call this proof.
        for (decl, expression) in [
            (producer, nested),
            (leaf, self.literal_leaf_body(leaf, ty)?),
        ] {
            let declared = names.index().declarations().get(decl.index())?;
            let node = ast.items().get(declared.root()).ok()?;
            let Item::Function {
                extension_receiver: None,
                parameters,
                type_parameters,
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
            } = node.payload()
            else {
                return None;
            };
            if !parameters.is_empty()
                || !type_parameters.is_empty()
                || *actual != expression
                || !self.empty_scalar_relay_scope(declared.root(), node.span(), expression)?
            {
                return None;
            }
        }
        Some(())
    }

    // Exact indexed declaration marker and its actual File scope.
    // No whole-unit declaration/root scan.
    pub(super) fn relay_top_level(&self, decl: DeclarationId) -> Option<bool> {
        let names = self.inputs.names.names();
        let record = names.index().declarations().get(decl.index())?;
        let id = names.declaration_symbol(decl)?;
        let source = names.source_units().get(id.source_unit().index())?;
        let indexed = names.index().source_units().get(id.source_unit().index())?;
        let symbol = source.resolution().symbols().get(id.symbol().index())?;
        let scope = source.resolution().scopes().get(symbol.scope().index())?;
        Some(
            record.id() == decl
                && record.source_unit() == self.inputs.source_unit
                && id.source_unit() == record.source_unit()
                && source.source_unit() == id.source_unit()
                && indexed.id() == id.source_unit()
                && indexed.source_id() == self.inputs.parsed.source_id()
                && symbol.id() == id.symbol()
                && symbol.kind() == SymbolKind::Function
                && symbol.span() == record.name_span()
                && scope.kind() == ScopeKind::File,
        )
    }

    fn literal_leaf_body(&self, decl: DeclarationId, ty: UnitTypeId) -> Option<ExpressionId> {
        let inputs = self.inputs;
        let record = inputs
            .names
            .names()
            .index()
            .declarations()
            .get(decl.index())?;
        let ast = inputs.parsed.ast();
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Expression { expression, .. },
                    ..
                },
            ..
        } = ast.items().get(record.root()).ok()?.payload()
        else {
            return None;
        };
        (matches!(
            ast.expressions().get(*expression).ok()?.payload(),
            Expression::Literal(LiteralKind::Integer(_))
        ) && self.expression_type_of(self.id(*expression)) == Some(ty)
            && inputs.typed.expression_falls_through(self.id(*expression)) == Some(true))
        .then_some(*expression)
    }

    fn no_scalar_relay_call_facts(&self, id: UnitExpressionId) -> Option<bool> {
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        Some(
            index.call_loan_count(id, inputs.owned.loans()) == 0
                && index.direct_call_end_count(id, inputs.owned.direct_call_loan_ends()) == 0
                && index
                    .argument_contract_rows(id, inputs.owned.call_argument_contracts())
                    .is_empty()
                && index
                    .value_delivery_rows(id, inputs.owned.value_deliveries())
                    .is_empty()
                && self.empty_scalar_relay_points(&[id])?,
        )
    }

    fn empty_scalar_relay_scope(
        &self,
        item: lang_frontend::ast::ItemId,
        scope: lang_frontend::source::Span,
        expression: ExpressionId,
    ) -> Option<bool> {
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        let drops = inputs.owned.drops();
        if !index
            .candidates(inputs.names, inputs.source_unit, scope, drops)?
            .is_empty()
            || !index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    scope,
                    inputs.owned.conditional_receiver_drops(),
                )?
                .is_empty()
            || !self.scalar_relay_point_empty(UnitDropPoint::FunctionEntry(UnitItemId::new(
                inputs.source_unit,
                item,
            )))?
        {
            return Some(false);
        }
        let ast = inputs.parsed.ast();
        let mut ids = vec![self.id(expression)];
        if let Expression::Call { callee, .. } = ast.expressions().get(expression).ok()?.payload() {
            ids.push(self.id(*callee));
        }
        self.empty_scalar_relay_points(&ids)
    }

    fn empty_scalar_relay_points(&self, ids: &[UnitExpressionId]) -> Option<bool> {
        for &id in ids {
            for point in [
                UnitDropPoint::AfterExpression(id),
                UnitDropPoint::AfterBinaryOperands(id),
                UnitDropPoint::CallReturn(id),
                UnitDropPoint::ControlTransfer(id),
                UnitDropPoint::LambdaEntry(id),
                UnitDropPoint::BeforeReplacement(id),
                UnitDropPoint::AfterReplacement(id),
            ] {
                if !self.scalar_relay_point_empty(point)? {
                    return Some(false);
                }
            }
            for branch in 0..2 {
                for point in [
                    UnitDropPoint::BranchEntry {
                        control: id,
                        branch,
                    },
                    UnitDropPoint::BranchExit {
                        control: id,
                        branch,
                    },
                ] {
                    if !self.scalar_relay_point_empty(point)? {
                        return Some(false);
                    }
                }
            }
        }
        Some(true)
    }

    fn scalar_relay_point_empty(&self, point: UnitDropPoint) -> Option<bool> {
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        Some(
            index.emission_rows(point, inputs.owned.drops()).is_empty()
                && index
                    .first_conditional_emission(point, inputs.owned.conditional_receiver_drops())
                    .is_none()
                && index
                    .direct_call_end_rows(point, inputs.owned.direct_call_loan_ends())
                    .is_empty()
                && index
                    .binding_end_rows(point, inputs.owned.borrow_results().ends())
                    .is_empty(),
        )
    }
}
