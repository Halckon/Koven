//! Subset rules for integer intrinsics (`inv`, checked conversions), prefix `+`/`-`,
//! `IntRange`/`LongRange` value operations, and `String.clone()` (SPEC-0371).
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    parser::{
        AssignmentOperator, BinaryOperator, Expression, Item, LiteralKind, PrefixOperator,
        Statement, StringPart, VariableKind,
    },
    type_checking::{
        BuiltinType, IntegerOperationKind, ParameterMode, StringOperationKind, UnitExpressionId,
        UnitStatementId, UnitTypeId, UnitTypeKind,
    },
};

use super::{Checker, RefineBody};

impl Checker<'_, '_> {
    /// SPEC-0454 only supplies a trigger; the enclosing signature/body/drop checks still apply.
    pub(super) fn linear_scalar_body(&self) -> bool {
        self.inputs.function_item.is_some()
            && self.inputs.receiver.is_none()
            && self.inputs.static_self.is_none()
            && self.inputs.borrow_return.is_none()
            && self.inputs.carrier_return.is_none()
            && self.linear_scalar_parameters()
            && (self.scalar(self.inputs.return_type) || self.unit(self.inputs.return_type))
            && match self.inputs.body {
                RefineBody::Expression(expression) => self.linear_scalar_expression(expression),
                RefineBody::Block(statement) => self.linear_scalar_statement(statement),
                RefineBody::Lambda(_) => false,
            }
    }

    /// The existing imported Shared receiver can read its own concrete scalar
    /// field and use it in checked arithmetic without a receiver ABI change.
    pub(super) fn borrowed_receiver_field_arithmetic(&self) -> Option<()> {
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
    pub(super) fn borrowed_receiver_static_string(&self) -> bool {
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
    pub(super) fn borrowed_value_receiver_call_arithmetic(&self) -> Option<()> {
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
    pub(super) fn constructed_receiver_scalar_condition(&self) -> Option<()> {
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

    fn linear_scalar_parameters(&self) -> bool {
        use lang_frontend::ownership_checking::OwnershipBindingKind;

        let inputs = self.inputs;
        let mut entry_owner = None;
        for (symbol, mode) in inputs.parameters.iter().zip(&inputs.modes) {
            let Some(ty) = self.symbol_type(*symbol) else {
                return false;
            };
            if !matches!(mode, ParameterMode::Value | ParameterMode::Borrow) {
                return false;
            }
            if self.scalar(ty) {
                continue;
            }
            // The shared entry-drop emitter retires one unused pure owner
            // before the scalar body. Do not let a reference to an observed
            // resource (including one contained in a class) qualify this.
            if *mode != ParameterMode::Value
                || !(self.string(ty) || self.closed_nonresource_class(ty))
                || inputs.owned.binding_kind(*symbol) != Some(OwnershipBindingKind::Owned)
                || entry_owner.replace(*symbol).is_some()
            {
                return false;
            }
        }
        entry_owner.is_none_or(|owner| {
            inputs.substitutions.is_empty()
                && inputs
                    .function_item
                    .is_some_and(|item| self.unique_owned_entry_drop(item, owner))
        })
    }

    /// An empty ordinary sink needs only the already checked entry drop.
    pub(super) fn empty_owned_class_sink(&self) -> bool {
        use lang_frontend::ownership_checking::OwnershipBindingKind;

        let inputs = self.inputs;
        let (RefineBody::Block(body), Some(item), [parameter]) = (
            &inputs.body,
            inputs.function_item,
            inputs.parameters.as_slice(),
        ) else {
            return false;
        };
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.modes.as_slice() != [ParameterMode::Value]
            || !self.unit(inputs.return_type)
            || inputs.owned.binding_kind(*parameter) != Some(OwnershipBindingKind::Owned)
            || !inputs.parsed.ast().statements().get(*body).is_ok_and(|node| {
                matches!(node.payload(), Statement::Block { elements } if elements.is_empty())
            })
        {
            return false;
        }
        let Some(ty) = self.symbol_type(*parameter) else {
            return false;
        };
        self.closed_nonresource_class(ty) && self.unique_owned_entry_drop(item, *parameter)
    }

    pub(super) fn closed_nonresource_class(&self, ty: UnitTypeId) -> bool {
        self.class(ty)
            && self.inputs.typed.is_resource_type(ty) == Some(false)
            && matches!(self.inputs.typed.types().get(ty),
                Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
    }

    fn unique_owned_entry_drop(
        &self,
        item: lang_frontend::ast::ItemId,
        parameter: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        use lang_frontend::{
            ownership_checking::{UnitDropPoint, UnitDropTarget},
            type_checking::UnitItemId,
        };
        let inputs = self.inputs;
        let point = UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item));
        let facts = inputs.owned.drops();
        let (rows, fallback) = match inputs.drop_index {
            Some(index) => (index.emission_rows(point, facts), &[][..]),
            None => (&[][..], facts),
        };
        let mut entry = rows
            .iter()
            .filter_map(|&row| facts.get(row))
            .chain(fallback)
            .filter(|fact| fact.point() == point);
        entry.next().is_some_and(|drop| {
            drop.target() == UnitDropTarget::Named(parameter) && !drop.is_conditional_temporary()
        }) && entry.next().is_none()
    }

    /// Direct owner transfer requires no ambient route trigger. The
    /// ordinary body/signature and drop checks remain authoritative. A concrete
    /// class may also coexist with a distinct, exactly retired entry owner.
    pub(super) fn direct_owned_parameter_identity(&self) -> bool {
        use lang_frontend::{
            ownership_checking::OwnershipBindingKind, type_checking::ExpressionCategory,
        };

        let inputs = self.inputs;
        let RefineBody::Expression(expression) = inputs.body else {
            return false;
        };
        let Some(parameter) = self.reference(expression) else {
            return false;
        };
        let Some(item) = inputs.function_item else {
            return false;
        };
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.parameters.len() != inputs.modes.len()
            || !inputs
                .parameters
                .iter()
                .zip(&inputs.modes)
                .all(|(&symbol, &mode)| {
                    mode == ParameterMode::Value
                        && inputs.owned.binding_kind(symbol) == Some(OwnershipBindingKind::Owned)
                })
            || inputs.typed.expression_category(self.id(expression))
                != Some(ExpressionCategory::Place)
            || !matches!(
                inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(expression)
                    .ok()
                    .map(|node| node.payload()),
                Some(Expression::Name)
            )
        {
            return false;
        }
        let Some(original) = inputs.typed.symbol_type(parameter) else {
            return false;
        };
        let concrete = inputs.return_type;
        if inputs.typed.expression_type(self.id(expression)) != Some(original)
            || self.symbol_type(parameter) != Some(concrete)
        {
            return false;
        }
        if inputs.substitutions.is_empty() {
            if original != concrete {
                return false;
            }
            return match inputs.parameters.as_slice() {
                [only] => {
                    *only == parameter
                        && (self.string(concrete) || self.closed_nonresource_class(concrete))
                }
                [first, second] if self.closed_nonresource_class(concrete) => {
                    let retired = match (*first == parameter, *second == parameter) {
                        (true, false) => *second,
                        (false, true) => *first,
                        _ => return false,
                    };
                    self.symbol_type(retired)
                        .is_some_and(|ty| self.closed_nonresource_class(ty))
                        && self.unique_owned_entry_drop(item, retired)
                }
                _ => false,
            };
        }
        let Some(UnitTypeKind::TypeParameter(type_parameter)) = inputs.typed.types().get(original)
        else {
            return false;
        };
        inputs.parameters.as_slice() == [parameter]
            && inputs.substitutions.len() == 1
            && inputs.substitutions.get(type_parameter) == Some(&concrete)
            && (self.string(concrete) || self.closed_nonresource_class(concrete))
    }

    /// Two owned String results from planner-selected direct qualified-super
    /// calls can use the existing concat emitter and imported receiver ABI.
    pub(super) fn qualified_super_string_concat(&self) -> Option<()> {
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

    /// Use the ordinary String binary emitter without an unrelated route trigger.
    /// Every declared input participates. An owned operand must have a
    /// checked, source-qualified retirement after the binary uses it.
    pub(super) fn closed_string_binary_return(&self) -> bool {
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
            || !inputs.substitutions.is_empty()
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

    /// Restrict shape, not semantics: typed facts and the normal Checker validate each node.
    pub(super) fn linear_scalar_expression(&self, expression: ExpressionId) -> bool {
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        let ty = self.expression_type(expression);
        // The ordinary typed backend already handles these primitive
        // values locally. Keep callable parameter/return admission separate.
        let scalar = ty.is_some_and(|ty| self.nullable_scalar_inner(ty));
        let value_or_exit = scalar || ty.is_some_and(|ty| self.unit(ty) || self.nothing(ty));
        match node.payload() {
            Expression::Literal(_) | Expression::Name => scalar,
            Expression::Group { expression } => self.linear_scalar_expression(*expression),
            Expression::Prefix { operand, .. } => scalar && self.linear_scalar_expression(*operand),
            Expression::Binary { left, right, .. } => {
                scalar
                    && self.linear_scalar_expression(*left)
                    && self.linear_scalar_expression(*right)
            }
            Expression::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                value_or_exit
                    && self.linear_scalar_expression(*condition)
                    && self.linear_scalar_statement(*then_branch)
                    && else_branch.is_none_or(|branch| self.linear_scalar_statement(branch))
            }
            Expression::Call { arguments, .. } => {
                value_or_exit
                    && arguments
                        .iter()
                        .all(|argument| self.linear_scalar_expression(argument.value))
            }
            Expression::Assignment {
                target,
                operator: AssignmentOperator::Assign,
                value,
                ..
            } => self.linear_scalar_expression(*target) && self.linear_scalar_expression(*value),
            Expression::Assignment {
                target,
                operator,
                value,
                ..
            } => {
                let Some(symbol) = self.reference(*target) else {
                    return false;
                };
                let Some(target_ty) = self.expression_type(*target) else {
                    return false;
                };
                matches!(
                    self.inputs
                        .parsed
                        .ast()
                        .expressions()
                        .get(*target)
                        .ok()
                        .map(|node| node.payload()),
                    Some(Expression::Name)
                ) && self.parameter_mode(symbol).is_none()
                    && self.integer_type(target_ty)
                    && self.expression_type(*value) == Some(target_ty)
                    && self
                        .inputs
                        .typed
                        .assignment(self.id(expression))
                        .is_some_and(|fact| {
                            fact.target() == self.id(*target)
                                && fact.value() == self.id(*value)
                                && fact.operator() == *operator
                                && self.c(fact.target_type()) == target_ty
                        })
                    && self.linear_scalar_expression(*value)
            }
            Expression::Return { value, .. } => {
                value.is_none_or(|value| self.linear_scalar_expression(value))
            }
            Expression::Break { .. } | Expression::Continue { .. } => true,
            _ => false,
        }
    }

    /// Borrow the real static message up to the process-fatal terminator. A
    /// normal CallReturn End/Drop is neither available nor emitted here.
    fn literal_string_abort(&self, expression: ExpressionId) -> bool {
        use lang_frontend::{
            ownership_checking::{LoanKind, UnitLoanTarget},
            type_checking::{ExpressionCategory, UnitCallTarget},
        };
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let call = self.id(expression);
        let Ok(node) = ast.expressions().get(expression) else {
            return false;
        };
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return false;
        };
        let [argument] = arguments.as_slice() else {
            return false;
        };
        let message = self.id(argument.value);
        let (Some(descriptor), Some(index)) = (inputs.typed.call(call), inputs.drop_index) else {
            return false;
        };
        if argument.mode_marker.is_some()
            || argument.named_prefix.is_some()
            || !type_arguments.is_empty()
            || !matches!(descriptor.target(), UnitCallTarget::External(_))
            || !descriptor.aborts()
            || descriptor.receiver().is_some()
            || !self.nothing(self.c(descriptor.return_type()))
            || inputs.typed.expression_falls_through(call) != Some(false)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(message)
            || inputs.typed.expression_falls_through(message) != Some(true)
            || !matches!(descriptor.arguments(), [mapping] if mapping.argument_index() == 0
                && mapping.parameter_index() == 0 && mapping.mode() == ParameterMode::Borrow
                && mapping.category() == ExpressionCategory::Temporary && !mapping.crosses_thread()
                && self.string(self.c(mapping.parameter_type()))
                && self.expression_type_of(message) == Some(self.c(mapping.parameter_type())))
        {
            return false;
        }
        if !ast.expressions().get(argument.value).is_ok_and(|node| {
            matches!(node.payload(), Expression::String { parts }
                if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        }) {
            return false;
        }
        let loans = inputs.owned.loans();
        index.call_loan_count(call, loans) == 1
            && index
                .exact_call_loan(call, message, loans)
                .is_some_and(|loan| {
                    loan.kind() == LoanKind::Shared
                        && loan.target() == &UnitLoanTarget::Temporary(message)
                })
    }

    pub(super) fn linear_scalar_statement(&self, statement: StatementId) -> bool {
        let Ok(node) = self.inputs.parsed.ast().statements().get(statement) else {
            return false;
        };
        match node.payload() {
            Statement::Block { elements } | Statement::ControlBody { elements } => elements
                .iter()
                .all(|element| self.linear_scalar_statement(*element)),
            Statement::While {
                condition, body, ..
            } => self.linear_scalar_expression(*condition) && self.linear_scalar_statement(*body),
            Statement::Loop { body, .. } => {
                self.inputs.typed.loop_falls_through(
                    lang_frontend::type_checking::UnitStatementId::new(
                        self.inputs.source_unit,
                        statement,
                    ),
                ) == Some(true)
                    && self.linear_scalar_statement(*body)
            }
            Statement::Expression { expression } => {
                self.linear_scalar_expression(*expression)
                    || self.literal_string_abort(*expression)
                    || crate::ssa::refine::nullable_when::static_output(
                        self.inputs,
                        *expression,
                        Some(UnitStatementId::new(self.inputs.source_unit, statement)),
                    )
                    .is_some()
            }
            Statement::LocalVariable { declaration } => self
                .inputs
                .parsed
                .ast()
                .items()
                .get(*declaration)
                .is_ok_and(|item| {
                    matches!(item.payload(),
                    Item::Variable { kind: VariableKind::Val | VariableKind::Var, initializer, .. }
                        if self.linear_scalar_expression(*initializer))
                }),
            _ => false,
        }
    }

    pub(super) fn range_type(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.kind(ty),
            Some(UnitTypeKind::Builtin(
                BuiltinType::IntRange | BuiltinType::LongRange
            ))
        )
    }

    pub(super) fn prefix_integer(
        &mut self,
        operator: PrefixOperator,
        operand: ExpressionId,
    ) -> bool {
        let Ok(node) = self.inputs.parsed.ast().expressions().get(operand) else {
            return false;
        };
        if operator == PrefixOperator::Minus
            && let Expression::Literal(LiteralKind::Integer(kind)) = node.payload()
        {
            return self
                .inputs
                .sources
                .slice(node.span())
                .ok()
                .and_then(|text| {
                    lang_frontend::type_checking::integer_literal_magnitude(text, *kind)
                })
                .is_some_and(|magnitude| {
                    magnitude == (1u128 << 127)
                        || i128::try_from(magnitude)
                            .ok()
                            .and_then(i128::checked_neg)
                            .is_some()
                });
        }
        self.expression(operand)
    }

    pub(super) fn integer_operation(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.integer_operation(id) else {
            return false;
        };
        let receiver_ty = self.c(descriptor.receiver_type());
        let result_ty = self.c(descriptor.result_type());
        let kind_ok = match descriptor.kind() {
            IntegerOperationKind::Invert => receiver_ty == result_ty,
            IntegerOperationKind::CheckedConvert => true,
        };
        let ok = descriptor.expression() == id
            && descriptor.receiver().source_unit() == self.inputs.source_unit
            && self.integer_type(receiver_ty)
            && self.integer_type(result_ty)
            && kind_ok
            && self.expression_type_of(descriptor.receiver()) == Some(receiver_ty)
            && self.expression_type(expression) == Some(result_ty)
            && crate::ssa::integer::intrinsic_receiver_matches(
                self.inputs.parsed,
                expression,
                descriptor.receiver().expression(),
            )
            && self.expression(descriptor.receiver().expression());
        self.migrated |= ok;
        ok
    }

    pub(super) fn integer_range_operation(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.integer_range_operation(id).copied() else {
            return false;
        };
        let left_ty = self.c(descriptor.left_type());
        let right_ty = self.c(descriptor.right_type());
        let result_ty = self.c(descriptor.result_type());
        let types = [left_ty, right_ty, result_ty].map(|ty| match self.kind(ty) {
            Some(UnitTypeKind::Builtin(builtin)) => Some(*builtin),
            _ => None,
        });
        let ok = descriptor.expression() == id
            && descriptor.left().source_unit() == self.inputs.source_unit
            && descriptor.right().source_unit() == self.inputs.source_unit
            && self.expression_type_of(descriptor.left()) == Some(left_ty)
            && self.expression_type_of(descriptor.right()) == Some(right_ty)
            && self.expression_type(expression) == Some(result_ty)
            && crate::ssa::integer::matches_range_fact(
                self.inputs.parsed,
                expression,
                descriptor.left().expression(),
                descriptor.right().expression(),
                descriptor.kind(),
                types,
            )
            && self.expression(descriptor.left().expression())
            && self.expression(descriptor.right().expression());
        self.migrated |= ok;
        ok
    }

    pub(super) fn string_operation(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        if let Some(receiver) = self.inputs.non_completing_projection_receiver(id) {
            return self.expression(receiver);
        }
        let Some(descriptor) = self.inputs.typed.string_operation(id) else {
            return false;
        };
        let Some(effect) = self.inputs.owned.string_effect(id) else {
            return false;
        };
        if descriptor.kind() != StringOperationKind::Clone
            || descriptor.receiver_mode() != ParameterMode::Borrow
            || descriptor.result_mode() != ParameterMode::Value
            || effect.receiver() != descriptor.receiver()
            || effect.receiver_type() != descriptor.receiver_type()
            || effect.result_type() != descriptor.result_type()
            || effect.kind() != descriptor.kind()
            || descriptor.receiver().source_unit() != self.inputs.source_unit
            || !self.string(self.c(descriptor.receiver_type()))
            || !self.string(self.c(descriptor.result_type()))
        {
            return false;
        }
        let receiver = descriptor.receiver().expression();
        let receiver_ty = self.c(descriptor.receiver_type());
        self.string_clone_receiver(expression, receiver, receiver_ty)
    }

    pub(super) fn string_clone_receiver(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_ty: UnitTypeId,
    ) -> bool {
        if self.borrowed_string_name(receiver)
            || self.borrowed_rc_payload(expression, receiver, receiver_ty)
            || self.borrowed_container_element(expression, receiver, receiver_ty)
        {
            self.migrated = true;
            return true;
        }
        if let Some(ok) = self.string_proof_operand(receiver) {
            self.migrated |= ok;
            return ok;
        }
        let temporary_parent = match self
            .inputs
            .shared_display_receiver(self.id(expression), self.id(receiver))
        {
            Some(lang_frontend::ownership_checking::UnitReceiverOwnershipTarget::Temporary(
                owner,
            )) => Some(*owner),
            _ => None,
        };
        if self.shared_field_read_type(receiver, temporary_parent) == Some(receiver_ty) {
            self.migrated = true;
            return true;
        }
        let ok = self.expression(receiver);
        self.migrated |= ok;
        ok
    }

    pub(super) fn operand(
        &mut self,
        binary: ExpressionId,
        expression: ExpressionId,
        string: bool,
    ) -> bool {
        if string {
            if self.borrowed_string_name(expression) {
                return true;
            }
            if let Some(ok) = self.string_proof_operand(expression) {
                return ok;
            }
            if self
                .inputs
                .has_shared_field_operand_loan(binary, expression)
            {
                let projection = self
                    .inputs
                    .typed
                    .aggregate_projection(self.id(self.ungrouped(expression)));
                let admitted = if let Some(ok) =
                    projection.and_then(|projection| self.borrowed_enum_payload(projection))
                {
                    ok && self
                        .expression_type(expression)
                        .is_some_and(|ty| self.string(ty))
                } else {
                    self.shared_field_read_type(expression, None)
                        .is_some_and(|ty| self.string(ty))
                };
                self.migrated |= admitted;
                return admitted;
            }
        }
        self.expression(expression)
    }

    /// The caller has selected a String operation that reads through a shared proof.
    pub(super) fn string_proof_operand(&mut self, expression: ExpressionId) -> Option<bool> {
        let root = self.ungrouped(expression);
        let id = self.id(root);
        let fact = self.inputs.typed.non_null_use(id)?;
        let ok = self.string(self.c(fact.narrowed_type()))
            && self.reference(root) == Some(fact.symbol())
            && self.known.contains(&fact.symbol())
            && self.view_symbols.contains(&fact.symbol());
        if ok && self.inputs.typed.nullable_when_use(id).is_some() {
            self.string_when_reads.insert(id);
        }
        Some(ok)
    }

    pub(super) fn shared_field_read_type(
        &mut self,
        expression: ExpressionId,
        temporary_parent: Option<UnitExpressionId>,
    ) -> Option<UnitTypeId> {
        self.field_read_type(expression, temporary_parent, true)
    }

    pub(super) fn stable_index_field_type(
        &mut self,
        expression: ExpressionId,
    ) -> Option<UnitTypeId> {
        self.field_read_type(expression, None, false)
    }

    fn field_read_type(
        &mut self,
        expression: ExpressionId,
        temporary_parent: Option<UnitExpressionId>,
        allow_rc_parent: bool,
    ) -> Option<UnitTypeId> {
        use super::receiver::Owner;
        use lang_frontend::type_checking::{
            UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        };
        let root = self.ungrouped(expression);
        let id = self.id(root);
        let typed = self.inputs.typed;
        let projection = typed.aggregate_projection(id)?;
        let field_ty = self.c(projection.ty());
        if projection.kind() != UnitAggregateProjectionKind::Field
            || self.expression_type_of(id) != Some(field_ty)
            || !self.storage_type(field_ty)
            || !self.unspecialized(root)
        {
            return None;
        }
        let parent_ty = match projection.receiver() {
            UnitAggregateProjectionReceiver::This(declaration) => {
                self.owner_type(Owner::This(declaration), ParameterMode::Borrow)?
            }
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return None;
                }
                let receiver_expr = receiver.expression();
                if typed
                    .aggregate_projection(self.id(self.ungrouped(receiver_expr)))
                    .is_some()
                {
                    let parent =
                        self.field_read_type(receiver_expr, temporary_parent, allow_rc_parent)?;
                    if !(self.class(parent)
                        || self.value_class(parent)
                        || self.move_value_class(parent))
                    {
                        return None;
                    }
                    parent
                } else if allow_rc_parent && let Some(parent) = self.rc_value_owner(receiver_expr) {
                    parent
                } else if temporary_parent == Some(receiver)
                    || temporary_parent == Some(self.id(self.ungrouped(receiver_expr)))
                {
                    let parent = self.expression_type(receiver_expr)?;
                    if self
                        .inputs
                        .typed
                        .expression_falls_through(self.id(receiver_expr))
                        != Some(true)
                        || !self.expression(receiver_expr)
                    {
                        return None;
                    }
                    parent
                } else {
                    let root = self.ungrouped(receiver_expr);
                    if !self.plain(receiver_expr)
                        || !self.plain(root)
                        || !matches!(
                            self.inputs
                                .parsed
                                .ast()
                                .expressions()
                                .get(root)
                                .ok()?
                                .payload(),
                            Expression::Name | Expression::This
                        )
                    {
                        return None;
                    }
                    self.owner_type(Owner::Expression(root), ParameterMode::Borrow)?
                }
            }
        };
        let is_field = self.class_field(parent_ty, projection.field())
            || ((self.value_class(parent_ty) || self.move_value_class(parent_ty))
                && self.value_signature(parent_ty).is_some_and(|(nominal, _)| {
                    nominal
                        .fields()
                        .iter()
                        .any(|candidate| candidate.symbol() == projection.field())
                }));
        is_field.then_some(field_ty)
    }

    pub(super) fn numeric_for(
        &mut self,
        statement: lang_frontend::ast::StatementId,
        source: ExpressionId,
        body: lang_frontend::ast::StatementId,
    ) -> bool {
        let statement_id =
            lang_frontend::type_checking::UnitStatementId::new(self.inputs.source_unit, statement);
        if self.inputs.typed.map_iteration(statement_id).is_some() {
            return false;
        }
        let Some(plan) = self.inputs.owned.iteration(statement_id) else {
            return false;
        };
        let descriptor = plan.descriptor();
        let source_id = self.id(source);
        if self.inputs.typed.sequential_iteration(statement_id) != Some(descriptor)
            || !matches!(
                descriptor.provider(),
                lang_frontend::type_checking::IterationProvider::NumericRange(
                    BuiltinType::Int | BuiltinType::Long
                )
            )
            || descriptor.statement() != statement_id
            || descriptor.source() != source_id
            || plan.source_access()
                != lang_frontend::ownership_checking::UnitIterationSourceAccess::Owned
            || plan.source_kind()
                != &lang_frontend::ownership_checking::IterationSource::OwnedSnapshot(source_id)
        {
            return false;
        }
        let element_ty = self.c(descriptor.element_type());
        let source_ty = self.c(descriptor.source_type());
        if !self.integer_type(element_ty)
            || !self.range_type(source_ty)
            || self.expression_type(source) != Some(source_ty)
            || !self.expression(source)
        {
            return false;
        }
        match descriptor.binding() {
            lang_frontend::type_checking::UnitSequentialIterationBinding::Discard => {}
            lang_frontend::type_checking::UnitSequentialIterationBinding::Name(symbol) => {
                if self.symbol_type(*symbol) != Some(element_ty) {
                    return false;
                }
                self.known.insert(*symbol);
            }
            lang_frontend::type_checking::UnitSequentialIterationBinding::Destructure(_) => {
                return false;
            }
        }
        let ok = self.loop_body(body);
        self.migrated |= ok;
        ok
    }

    pub(super) fn constant_materialization(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(facts) = self.inputs.typed.constants() else {
            return false;
        };
        let Ok(index) = facts
            .uses()
            .binary_search_by_key(&id, |use_| use_.expression())
        else {
            return false;
        };
        let descriptor = &facts.uses()[index];
        if let Some(owned) = self.inputs.constant_owned {
            let Some(plan) = owned.materialization_at(id) else {
                return false;
            };
            if plan.descriptor() != descriptor {
                return false;
            }
        }
        let Some(ty) = self.expression_type(expression) else {
            return false;
        };
        let supported = match descriptor.value() {
            lang_frontend::type_checking::ConstValue::Boolean(_) => matches!(
                self.kind(ty),
                Some(UnitTypeKind::Builtin(BuiltinType::Boolean))
            ),
            lang_frontend::type_checking::ConstValue::Integer { .. } => self.integer_type(ty),
            lang_frontend::type_checking::ConstValue::Char(_) => matches!(
                self.kind(ty),
                Some(UnitTypeKind::Builtin(BuiltinType::Char))
            ),
            lang_frontend::type_checking::ConstValue::String(_) => self.string(ty),
        };
        if supported {
            self.migrated = true;
        }
        supported
    }
}

pub(in crate::ssa::refine) mod control;
