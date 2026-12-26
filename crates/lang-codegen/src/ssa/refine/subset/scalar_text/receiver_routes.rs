//! Exact scalar and String routes with existing qualified receiver contracts.
use super::*;

impl Checker<'_, '_> {
    /// The existing imported Shared receiver can read its own concrete scalar
    /// field and use it in checked arithmetic without a receiver ABI change.
    pub(in crate::ssa::refine::subset) fn borrowed_receiver_field_arithmetic(&self) -> Option<()> {
        use lang_frontend::type_checking::{
            UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        };
        let inputs = self.inputs;
        let receiver = inputs.receiver?;
        if inputs.function_item.is_none()
            || receiver.mode != ParameterMode::Borrow
            || !inputs.parameters.is_empty()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !self.closed_nonresource_class(receiver.ty)
            || !self.integer_type(inputs.return_type)
        {
            return None;
        }
        let RefineBody::Expression(body) = inputs.body else {
            return None;
        };
        let ast = inputs.parsed.ast();
        let Expression::Binary {
            left,
            operator,
            right,
            ..
        } = ast.expressions().get(body).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            operator,
            BinaryOperator::Add
                | BinaryOperator::Subtract
                | BinaryOperator::Multiply
                | BinaryOperator::Divide
                | BinaryOperator::Remainder
        ) || self.expression_type(body) != Some(inputs.return_type)
            || self.expression_type(*left) != Some(inputs.return_type)
            || self.expression_type(*right) != Some(inputs.return_type)
        {
            return None;
        }
        let is_literal = |expr| {
            matches!(
                ast.expressions().get(expr).ok().map(|node| node.payload()),
                Some(Expression::Literal(LiteralKind::Integer(_)))
            )
        };
        let field = match (is_literal(*left), is_literal(*right)) {
            (true, false) => self.ungrouped(*right),
            (false, true) => self.ungrouped(*left),
            _ => return None,
        };
        let projection = inputs.typed.aggregate_projection(self.id(field))?;
        if projection.kind() != UnitAggregateProjectionKind::Field
            || self.c(projection.ty()) != inputs.return_type
            || !self.class_field(receiver.ty, projection.field())
        {
            return None;
        }
        let same_this = match projection.receiver() {
            UnitAggregateProjectionReceiver::This(owner) => owner == receiver.owner,
            UnitAggregateProjectionReceiver::Expression(actual) => {
                actual.source_unit() == inputs.source_unit
                    && matches!(
                        ast.expressions()
                            .get(self.ungrouped(actual.expression()))
                            .ok()
                            .map(|node| node.payload()),
                        Some(Expression::This)
                    )
            }
        };
        same_this.then_some(())
    }

    /// A pure expression body can create a String without touching the
    /// imported Shared receiver or changing the ordinary method ABI.
    pub(in crate::ssa::refine::subset) fn borrowed_receiver_static_string(&self) -> bool {
        let inputs = self.inputs;
        let Some(receiver) = inputs.receiver else {
            return false;
        };
        let RefineBody::Expression(expression) = inputs.body else {
            return false;
        };
        inputs.function_item.is_some()
            && receiver.mode == ParameterMode::Borrow
            && inputs.parameters.is_empty()
            && inputs.static_self.is_none()
            && inputs.borrow_return.is_none()
            && inputs.carrier_return.is_none()
            && inputs.substitutions.is_empty()
            && self.closed_nonresource_class(receiver.ty)
            && self.string(inputs.return_type)
            && self.expression_type(expression) == Some(inputs.return_type)
            && inputs.typed.expression_falls_through(self.id(expression)) == Some(true)
            && inputs
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .is_ok_and(|node| {
                    matches!(node.payload(), Expression::String { parts }
                    if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
                })
    }

    /// Closed checked scalar arithmetic over one real same-This value-class
    /// call. The emitter forwards the imported Shared loan, not a new owner.
    pub(in crate::ssa::refine::subset) fn borrowed_value_receiver_call_arithmetic(
        &self,
    ) -> Option<()> {
        use lang_frontend::{
            ownership_checking::{
                UnitDropPoint, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
            },
            type_checking::{
                CallableResultSource, UnitCallReceiverOrigin, UnitCallTarget, UnitCallableTarget,
            },
        };
        let inputs = self.inputs;
        let outer = inputs.receiver?;
        if inputs.function_item.is_none()
            || outer.mode != ParameterMode::Borrow
            || !inputs.parameters.is_empty()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !self.value_class(outer.ty)
            || inputs.typed.is_resource_type(outer.ty) != Some(false)
            || !self.integer_type(inputs.return_type)
        {
            return None;
        }
        let RefineBody::Expression(body) = inputs.body else {
            return None;
        };
        let ast = inputs.parsed.ast();
        let Expression::Binary {
            left,
            operator,
            right,
            ..
        } = ast.expressions().get(body).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            operator,
            BinaryOperator::Add
                | BinaryOperator::Subtract
                | BinaryOperator::Multiply
                | BinaryOperator::Divide
                | BinaryOperator::Remainder
        ) || [body, *left, *right]
            .into_iter()
            .any(|expr| self.expression_type(expr) != Some(inputs.return_type))
        {
            return None;
        }
        let literal = |expr| {
            ast.expressions().get(expr).is_ok_and(|node| {
                matches!(node.payload(), Expression::Literal(LiteralKind::Integer(_)))
            })
        };
        let expression = match (literal(*left), literal(*right)) {
            (true, false) => *right,
            (false, true) => *left,
            _ => return None,
        };
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(expression).ok()?.payload()
        else {
            return None;
        };
        let call = self.id(expression);
        let descriptor = inputs.typed.call(call)?;
        let UnitCallTarget::Symbol(target) = descriptor.target() else {
            return None;
        };
        let receiver = descriptor.receiver()?;
        if !arguments.is_empty()
            || !type_arguments.is_empty()
            || !descriptor.arguments().is_empty()
            || !descriptor.instance().type_arguments().is_empty()
            || descriptor.aborts()
            || descriptor.result_source() != CallableResultSource::Owned
            || self.c(descriptor.return_type()) != inputs.return_type
            || target.source_unit() != inputs.source_unit
            || receiver.mode() != ParameterMode::Borrow
            || receiver.is_qualified_super()
            || self.c(receiver.ty()) != outer.ty
            || inputs.typed.expression_falls_through(call) != Some(true)
            || inputs.owned.call_may_dispatch(call) != Some(true)
        {
            return None;
        }
        let actual_this = match receiver.origin() {
            UnitCallReceiverOrigin::ImplicitThis(owner) => owner == outer.owner,
            UnitCallReceiverOrigin::Expression(origin) => {
                origin.source_unit() == inputs.source_unit
                    && ast
                        .expressions()
                        .get(origin.expression())
                        .is_ok_and(|node| matches!(node.payload(), Expression::This))
            }
        };
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let key = site.dispatch_key()?;
        if !actual_this
            || !site.delegation().is_empty()
            || key.is_specialized()
            || key.target() != UnitCallableTarget::Symbol(target)
            || !inputs.function_ids.contains_key(key)
        {
            return None;
        }
        let index = inputs.single_receiver_facts?;
        let fact = index.receiver(inputs.owned, call)?;
        let end = index.unique_call_return_end(inputs.owned, call)?;
        let drop_index = inputs.drop_index?;
        let point = UnitDropPoint::CallReturn(call);
        (fact.source() == receiver.origin()
            && self.c(fact.receiver_type()) == outer.ty
            && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
            && fact.target() == &UnitReceiverOwnershipTarget::This(outer.owner)
            && !fact.is_receiver_reservation()
            && fact.activation_point().is_none()
            && end.receiver() == fact
            && end.point() == point
            && drop_index.call_loan_count(call, inputs.owned.loans()) == 0
            && [point, UnitDropPoint::AfterExpression(call)]
                .into_iter()
                .all(|point| {
                    drop_index
                        .emission_rows(point, inputs.owned.drops())
                        .is_empty()
                        && drop_index
                            .direct_call_end_rows(point, inputs.owned.direct_call_loan_ends())
                            .is_empty()
                }))
        .then_some(())
    }

    /// One locally constructed owner, retired by a checked scalar receiver
    /// call before the pure scalar condition can publish either branch.
    pub(in crate::ssa::refine::subset) fn constructed_receiver_scalar_condition(
        &self,
    ) -> Option<()> {
        use lang_frontend::{
            ownership_checking::ConstructionRootKind, parser::NameMarker,
            type_checking::UnitConstructionTarget,
        };
        let inputs = self.inputs;
        if inputs.function_item.is_none()
            || !inputs.parameters.is_empty()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let ast = inputs.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [local, control] = elements.as_slice() else {
            return None;
        };
        let Statement::LocalVariable { declaration } = ast.statements().get(*local).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let built = self.id(*initializer);
        let construction = inputs.typed.construction(built)?;
        let UnitConstructionTarget::Nominal(_) = construction.target() else {
            return None;
        };
        let plan = inputs.unique_construction_plan(built)?;
        let root = plan.root_obligation()?;
        if plan.target() != construction.target()
            || plan.terminating_operand().is_some()
            || root.construction() != built
            || root.kind() != ConstructionRootKind::HeapOwner
            || inputs.typed.expression_falls_through(built) != Some(true)
        {
            return None;
        }

        let Statement::Expression { expression } = ast.statements().get(*control).ok()?.payload()
        else {
            return None;
        };
        let Expression::If {
            condition,
            then_branch,
            else_branch,
            ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        if !self.linear_scalar_statement(*then_branch)
            || else_branch.is_some_and(|branch| !self.linear_scalar_statement(branch))
            || !self
                .expression_type(*expression)
                .is_some_and(|ty| self.unit(ty))
        {
            return None;
        }
        let Expression::Binary {
            left,
            operator:
                BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual,
            right,
            ..
        } = ast.expressions().get(*condition).ok()?.payload()
        else {
            return None;
        };
        let literal = |expr| {
            ast.expressions().get(expr).is_ok_and(|node| {
                matches!(node.payload(), Expression::Literal(LiteralKind::Integer(_)))
            })
        };
        let producer = match (literal(*left), literal(*right)) {
            (false, true) => *left,
            (true, false) => *right,
            _ => return None,
        };
        let result = self.expression_type(producer)?;
        if !self.integer_type(result)
            || self.expression_type(*left) != Some(result)
            || self.expression_type(*right) != Some(result)
        {
            return None;
        }
        let call = self.id(producer);
        let descriptor = inputs.typed.call(call)?;
        if self.c(descriptor.return_type()) != result {
            return None;
        }
        let (_, owner_name, owner_ty) =
            self.checked_named_receiver_owned_result(call, descriptor)?;
        (owner_name == *name
            && self.c(root.result_type()) == owner_ty
            && self.c(construction.result_type()) == owner_ty
            && self.expression_type(*initializer) == Some(owner_ty))
        .then_some(())
    }

    /// Two owned String results from planner-selected direct qualified-super
    /// calls can use the existing concat emitter and imported receiver ABI.
    pub(in crate::ssa::refine::subset) fn qualified_super_string_concat(&self) -> Option<()> {
        use lang_frontend::{
            ownership_checking::{
                UnitDropPoint, UnitDropTarget, UnitReceiverOwnershipKind,
                UnitReceiverOwnershipTarget,
            },
            type_checking::{
                CallableResultSource, ExpressionCategory, UnitCallReceiverOrigin, UnitCallTarget,
                UnitCallableTarget,
            },
        };
        let inputs = self.inputs;
        let outer = inputs.receiver?;
        if inputs.function_item.is_none()
            || outer.mode != ParameterMode::Borrow
            || !inputs.parameters.is_empty()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !self.closed_nonresource_class(outer.ty)
            || !self.string(inputs.return_type)
        {
            return None;
        }
        let RefineBody::Expression(body) = inputs.body else {
            return None;
        };
        let ast = inputs.parsed.ast();
        let Expression::Binary {
            left,
            operator: BinaryOperator::Add,
            right,
            ..
        } = ast.expressions().get(body).ok()?.payload()
        else {
            return None;
        };
        if self.expression_type(body) != Some(inputs.return_type) {
            return None;
        }
        let receiver_index = inputs.single_receiver_facts?;
        let drop_index = inputs.drop_index?;
        let mut targets = [None, None];
        for (slot, operand) in [*left, *right].into_iter().enumerate() {
            let Expression::Call {
                arguments,
                type_arguments,
                ..
            } = ast.expressions().get(operand).ok()?.payload()
            else {
                return None;
            };
            let id = self.id(operand);
            let actual = inputs.typed.call(id)?;
            let UnitCallTarget::Symbol(target) = actual.target() else {
                return None;
            };
            let recv = actual.receiver()?;
            let site = inputs.source_plan.call_site(inputs.source_token, id)?;
            let dispatch = site.dispatch_key()?;
            let fact = receiver_index.receiver(inputs.owned, id)?;
            let end = receiver_index.unique_call_return_end(inputs.owned, id)?;
            let point = UnitDropPoint::CallReturn(id);
            if !arguments.is_empty()
                || !type_arguments.is_empty()
                || !actual.arguments().is_empty()
                || !actual.instance().type_arguments().is_empty()
                || actual.aborts()
                || actual.result_source() != CallableResultSource::Owned
                || self.c(actual.return_type()) != inputs.return_type
                || self.expression_type(operand) != Some(inputs.return_type)
                || inputs.typed.expression_category(id) != Some(ExpressionCategory::Temporary)
                || inputs.typed.expression_falls_through(id) != Some(true)
                || !inputs.owned.call_site_was_entered(id)
                || inputs.owned.call_may_dispatch(id) != Some(true)
                || !recv.is_qualified_super()
                || recv.mode() != ParameterMode::Borrow
                || recv.origin() != UnitCallReceiverOrigin::ImplicitThis(outer.owner)
                || self.c(recv.ty()) != outer.ty
                || !site.delegation().is_empty()
                || dispatch.target() != UnitCallableTarget::Symbol(target)
                || dispatch.static_self() != Some(outer.ty)
                || !dispatch.type_arguments().is_empty()
                || !dispatch.callable_arguments().is_empty()
                || !inputs.function_ids.contains_key(dispatch)
                || fact.source() != recv.origin()
                || fact.target() != &UnitReceiverOwnershipTarget::This(outer.owner)
                || fact.receiver_type() != recv.ty()
                || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
                || fact.is_receiver_reservation()
                || fact.activation_point().is_some()
                || end.point() != point
                || end.receiver() != fact
                || drop_index.call_loan_count(id, inputs.owned.loans()) != 0
                || !drop_index
                    .emission_rows(point, inputs.owned.drops())
                    .is_empty()
                || !drop_index
                    .direct_call_end_rows(point, inputs.owned.direct_call_loan_ends())
                    .is_empty()
            {
                return None;
            }
            targets[slot] = Some(target);
        }
        if targets[0] == targets[1] {
            return None;
        }
        let point = UnitDropPoint::AfterBinaryOperands(self.id(body));
        let drops = inputs.owned.drops();
        let [second, first] = drop_index.emission_rows(point, drops) else {
            return None;
        };
        for (row, operand) in [(*second, *right), (*first, *left)] {
            let drop = drops.get(row)?;
            if drop.point() != point
                || drop.target() != UnitDropTarget::Temporary(self.id(operand))
                || drop.value_origin() != ast.expressions().get(operand).ok()?.span()
                || drop.is_conditional_temporary()
            {
                return None;
            }
        }
        Some(())
    }

    /// A registered concrete String instance of an Equatable template may
    /// reuse the same borrowed equality route, without claiming any other
    /// specialization or introducing an implicit capability implementation.
    fn concrete_equatable_string_pair(&self, expression: ExpressionId) -> Option<()> {
        use lang_frontend::{
            name_resolution::SymbolKind,
            ownership_checking::OwnershipBindingKind,
            type_checking::{Capability, UnitCallableTarget, UnitTypeParameterBound},
        };
        let inputs = self.inputs;
        let [first, second] = inputs.parameters.as_slice() else {
            return None;
        };
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        if first == second
            || inputs.modes.as_slice() != [ParameterMode::Borrow, ParameterMode::Borrow]
            || inputs.substitutions.len() != 1
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || inputs.return_type != inputs.typed.types().builtin(BuiltinType::Boolean)?
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return None;
        };
        if key.type_arguments() != [string]
            || key.static_self().is_some()
            || key.deinit_owner().is_some()
            || !key.callable_arguments().is_empty()
        {
            return None;
        }
        let declared = inputs
            .names
            .names()
            .index()
            .declarations()
            .get(declaration.index())?;
        if declared.id() != declaration
            || declared.source_unit() != inputs.source_unit
            || Some(declared.root()) != inputs.function_item
            || declared.kind() != SymbolKind::Function
        {
            return None;
        }
        let signature = inputs
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let [type_parameter] = signature.type_parameters() else {
            return None;
        };
        let [a, b] = signature.parameters() else {
            return None;
        };
        let bound = inputs.typed.signatures().type_parameter(*type_parameter)?;
        if bound.symbol() != *type_parameter
            || bound.bound() != UnitTypeParameterBound::Capability(Capability::Equatable)
            || inputs.substitutions.get(type_parameter) != Some(&string)
            || !inputs.typed.signatures().satisfies_equatable_bound(string)
            || signature.receiver().is_some()
            || signature.return_type() != inputs.return_type
        {
            return None;
        }
        let template = a.ty();
        if inputs.typed.types().get(template) != Some(&UnitTypeKind::TypeParameter(*type_parameter))
            || b.ty() != template
            || inputs.concrete(template) != Some(string)
        {
            return None;
        }
        for (parameter, symbol) in [(a, *first), (b, *second)] {
            if parameter.symbol() != Some(symbol)
                || parameter.mode() != ParameterMode::Borrow
                || inputs.typed.symbol_type(symbol) != Some(template)
                || inputs.owned.binding_kind(symbol) != Some(OwnershipBindingKind::Shared)
            {
                return None;
            }
        }
        let ast = inputs.parsed.ast();
        let Expression::Binary {
            operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
            left,
            right,
            ..
        } = ast.expressions().get(expression).ok()?.payload()
        else {
            return None;
        };
        let mut used = Vec::with_capacity(2);
        for operand in [*left, *right] {
            let root = self.ungrouped(operand);
            if inputs.typed.expression_type(self.id(root)) != Some(template)
                || !matches!(
                    ast.expressions().get(root).ok()?.payload(),
                    Expression::Name
                )
                || !self.borrowed_string_name(operand)
            {
                return None;
            }
            used.push(self.reference(root)?);
        }
        (used == [*first, *second] || used == [*second, *first]).then_some(())
    }

    /// Use the ordinary String binary emitter without an unrelated route trigger.
    /// Every declared input participates. An owned operand must have a
    /// checked, source-qualified retirement after the binary uses it.
    pub(in crate::ssa::refine::subset) fn closed_string_binary_return(&self) -> bool {
        use lang_frontend::ownership_checking::{
            OwnershipBindingKind, UnitDropPoint, UnitDropTarget,
        };

        let inputs = self.inputs;
        let RefineBody::Expression(expression) = inputs.body else {
            return false;
        };
        if inputs.function_item.is_none()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || (!inputs.substitutions.is_empty()
                && self.concrete_equatable_string_pair(expression).is_none())
            || inputs.parameters.len() > 2
            || inputs.parameters.len() != inputs.modes.len()
            || !inputs
                .parameters
                .iter()
                .zip(&inputs.modes)
                .all(|(&symbol, mode)| {
                    self.symbol_type(symbol).is_some_and(|ty| self.string(ty))
                        && matches!(
                            (mode, inputs.owned.binding_kind(symbol)),
                            (ParameterMode::Borrow, Some(OwnershipBindingKind::Shared))
                                | (ParameterMode::Value, Some(OwnershipBindingKind::Owned))
                        )
                })
            || self.expression_type(expression) != Some(inputs.return_type)
        {
            return false;
        }
        let expressions = inputs.parsed.ast().expressions();
        let Ok(node) = expressions.get(expression) else {
            return false;
        };
        let Expression::Binary {
            left,
            operator,
            right,
            ..
        } = node.payload()
        else {
            return false;
        };
        let has_parameters = !inputs.parameters.is_empty();
        let has_owner = inputs.modes.contains(&ParameterMode::Value);
        let result_ok = match operator {
            BinaryOperator::Add => self.string(inputs.return_type),
            BinaryOperator::Equal | BinaryOperator::NotEqual if has_parameters && !has_owner => {
                matches!(
                    self.kind(inputs.return_type),
                    Some(UnitTypeKind::Builtin(BuiltinType::Boolean))
                )
            }
            _ => false,
        };
        let mut used = [None, None];
        let operands_ok = result_ok
            && [*left, *right]
                .into_iter()
                .enumerate()
                .all(|(index, operand)| {
                    if self
                        .expression_type(operand)
                        .is_none_or(|ty| !self.string(ty))
                    {
                        return false;
                    }
                    let source = if has_parameters {
                        self.ungrouped(operand)
                    } else {
                        operand
                    };
                    expressions
                        .get(source)
                        .is_ok_and(|node| match node.payload() {
                            Expression::String { parts, .. } => {
                                parts.iter().all(|part| matches!(part, StringPart::Text(_)))
                            }
                            Expression::Name if has_parameters => {
                                used[index] = self.reference(source);
                                used[index]
                                    .is_some_and(|symbol| inputs.parameters.contains(&symbol))
                            }
                            _ => false,
                        })
                })
            && inputs
                .parameters
                .iter()
                .all(|symbol| used.contains(&Some(*symbol)));
        if !operands_ok || !has_owner {
            return operands_ok;
        }

        let Some(index) = inputs.drop_index else {
            return false;
        };
        let point = UnitDropPoint::AfterBinaryOperands(self.id(expression));
        let facts = inputs.owned.drops();
        let mut rows = index.emission_rows(point, facts).iter();
        // Observe both operands before touching either owned root. The
        // existing planner and emitter then retire the owned ones right to
        // left, leaving a Borrow parameter and the newly allocated result live.
        for symbol in used.into_iter().rev().flatten() {
            if self.parameter_mode(symbol) != Some(ParameterMode::Value) {
                continue;
            }
            let Some(fact) = rows.next().and_then(|&row| facts.get(row)) else {
                return false;
            };
            if fact.point() != point
                || fact.target() != UnitDropTarget::Named(symbol)
                || fact.is_conditional_temporary()
                || fact.value_origin().source_id() != node.span().source_id()
                || fact.value_origin().end() > node.span().start()
            {
                return false;
            }
        }
        rows.next().is_none()
    }
}
