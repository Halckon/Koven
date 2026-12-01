//! SPEC-0341 bounded caller routing triggers: owned String argument calls, owned-class
//! receiver calls, and literal String temporary calls. The complete subset precheck remains mandatory.
#[path = "named_receiver_argument.rs"]
mod receiver_argument;

use super::{Checker, RefineBody};
use lang_frontend::{
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
        UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget, UnitValueDeliveryKind,
    },
    parser::{
        Expression, IntegerLiteralKind, Item, LiteralKind, ParameterModeMarker, Statement,
        StringPart,
    },
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode,
        UnitCallReceiverOrigin, UnitCallTarget, UnitCallableTarget, UnitExpressionId, UnitTypeKind,
    },
};

impl Checker<'_, '_> {
    pub(super) fn bounded_named_call(&self) -> Option<UnitExpressionId> {
        self.bounded_named_borrow_call(false)
    }

    /// Route an ordinary class argument without enrolling it in the String receipt.
    pub(super) fn bounded_named_class_call(&self) -> Option<UnitExpressionId> {
        self.bounded_named_borrow_call(true)
    }

    /// The normal direct Borrow gate may also consume a locally constructed
    /// owner's final-use receipt. Nothing is inferred from the nominal type
    /// about whether either the loan or the owner actually ends.
    pub(super) fn bounded_constructed_local_borrow(&self) -> Option<()> {
        use lang_frontend::{
            name_resolution::SymbolKind,
            ownership_checking::ConstructionRootKind,
            parser::{NameMarker, VariableKind},
            type_checking::UnitConstructionTarget,
        };

        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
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
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [local, observer] = elements.as_slice() else {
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
        let created = self.id(*initializer);
        let ty = self.expression_type(*initializer)?;
        let constructor = inputs.typed.construction(created)?;
        let UnitConstructionTarget::Nominal(class) = constructor.target() else {
            return None;
        };
        let plan = inputs.unique_construction_plan(created)?;
        let root = plan.root_obligation()?;
        if !self.closed_nonresource_class(ty)
            || !matches!(self.kind(ty), Some(UnitTypeKind::Nominal { declaration, .. }) if *declaration == class)
            || self.c(constructor.result_type()) != ty
            || plan.target() != constructor.target()
            || plan.terminating_operand().is_some()
            || root.construction() != created
            || root.kind() != ConstructionRootKind::HeapOwner
            || self.c(root.result_type()) != ty
            || inputs.typed.expression_falls_through(created) != Some(true)
        {
            return None;
        }

        let Statement::Expression { expression } = ast.statements().get(*observer).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let symbol = self.reference(arg.value)?;
        let source = inputs
            .names
            .names()
            .source_units()
            .get(symbol.source_unit().index())?;
        let declared = source.resolution().symbols().get(symbol.symbol().index())?;
        if symbol.source_unit() != inputs.source_unit
            || declared.kind() != SymbolKind::Variable
            || declared.span() != *name
            || self.symbol_type(symbol) != Some(ty)
            || inputs
                .owned
                .formed_owned_locals()
                .binary_search(&symbol)
                .is_err()
        {
            return None;
        }
        let (call, argument) = self.named_borrow_statement(*observer, symbol, ty, false)?;
        let consumer = inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = consumer.target() else {
            return None;
        };
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let dispatch = site.dispatch_key()?;
        if !self.unit(self.c(consumer.return_type()))
            || !site.delegation().is_empty()
            || dispatch.target() != UnitCallableTarget::Declaration(target)
            || dispatch.is_specialized()
            || !inputs.function_ids.contains_key(dispatch)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(argument)
            || inputs.typed.expression_falls_through(call) != Some(true)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(call, argument, loans)?;
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let drops = inputs.owned.drops();
        let [end] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let [drop] = index.emission_rows(point, drops) else {
            return None;
        };
        let (end, drop) = (ends.get(*end)?, drops.get(*drop)?);
        (index.call_loan_count(call, loans) == 1
            && index.direct_call_end_count(call, ends) == 1
            && Self::named_loan_matches(loan, symbol)
            && end.point() == point
            && end.loan() == loan
            && end.preceding_drops() == 0
            && end.preceding_call_loan_ends() == 0
            && drop.point() == point
            && drop.target() == UnitDropTarget::Named(symbol)
            && drop.value_origin() == *name
            && !drop.is_conditional_temporary())
        .then_some(())
    }

    /// A local String borrowed only on the taken arm can leave the scalar
    /// continuation owner-free only through both independently emitted drops.
    pub(super) fn closed_branch_named_string_borrow(&self) -> Option<()> {
        use lang_frontend::{
            name_resolution::SymbolKind,
            parser::{NameMarker, VariableKind},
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
        let [local, remaining @ ..] = elements.as_slice() else {
            return None;
        };
        let control_index = remaining
            .iter()
            .position(|&statement| !self.linear_scalar_statement(statement))?;
        let [branching, continuation @ ..] = remaining.get(control_index..)? else {
            return None;
        };
        if !continuation
            .iter()
            .all(|&stmt| self.linear_scalar_statement(stmt))
        {
            return None;
        }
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
        let string = self.expression_type(*initializer)?;
        if !self.string(string)
            || !matches!(ast.expressions().get(*initializer).ok()?.payload(),
            Expression::String { parts } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
            || inputs.typed.expression_falls_through(self.id(*initializer)) != Some(true)
        {
            return None;
        }

        let Statement::Expression { expression } = ast.statements().get(*branching).ok()?.payload()
        else {
            return None;
        };
        let control = self.id(*expression);
        let Expression::If {
            condition,
            then_branch,
            else_branch,
            ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        if !self
            .expression_type(*expression)
            .is_some_and(|ty| self.unit(ty))
            || !self.linear_scalar_expression(*condition)
            || inputs.typed.expression_falls_through(self.id(*condition)) != Some(true)
            || self.condition_outcomes(*condition) != (true, true)
        {
            return None;
        }
        if let Some(branch) = else_branch
            && !matches!(ast.statements().get(*branch).ok()?.payload(),
                Statement::ControlBody { elements } | Statement::Block { elements } if elements.is_empty())
        {
            return None;
        }
        let observer = match ast.statements().get(*then_branch).ok()?.payload() {
            Statement::Expression { .. } => *then_branch,
            Statement::ControlBody { elements } | Statement::Block { elements } => {
                let [one] = elements.as_slice() else {
                    return None;
                };
                *one
            }
            _ => return None,
        };
        let Statement::Expression { expression } = ast.statements().get(observer).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let root = self.reference(arg.value)?;
        let var = inputs
            .names
            .names()
            .source_units()
            .get(root.source_unit().index())?
            .resolution()
            .symbols()
            .get(root.symbol().index())?;
        if root.source_unit() != inputs.source_unit
            || var.kind() != SymbolKind::Variable
            || var.span() != *name
            || self.symbol_type(root) != Some(string)
            || inputs
                .owned
                .formed_owned_locals()
                .binary_search(&root)
                .is_err()
        {
            return None;
        }
        let (call, operand) = self.named_borrow_statement(observer, root, string, false)?;
        let descriptor = inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let key = site.dispatch_key()?;
        if !self.unit(self.c(descriptor.return_type()))
            || key.target() != UnitCallableTarget::Declaration(target)
            || !site.delegation().is_empty()
            || key.is_specialized()
            || !inputs.function_ids.contains_key(key)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(operand)
            || inputs.typed.expression_falls_through(call) != Some(true)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(call, operand, loans)?;
        let taken = UnitDropPoint::CallReturn(call);
        let skipped = UnitDropPoint::BranchExit { control, branch: 1 };
        let ends = inputs.owned.direct_call_loan_ends();
        let drops = inputs.owned.drops();
        let [row] = index.direct_call_end_rows(taken, ends) else {
            return None;
        };
        let end = ends.get(*row)?;
        if index.call_loan_count(call, loans) != 1
            || index.direct_call_end_count(call, ends) != 1
            || !Self::named_loan_matches(loan, root)
            || end.loan() != loan
            || end.point() != taken
            || end.preceding_drops() != 0
            || end.preceding_call_loan_ends() != 0
            || !index.direct_call_end_rows(skipped, ends).is_empty()
        {
            return None;
        }
        for point in [taken, skipped] {
            let [row] = index.emission_rows(point, drops) else {
                return None;
            };
            let drop = drops.get(*row)?;
            if drop.point() != point
                || drop.target() != UnitDropTarget::Named(root)
                || drop.value_origin() != *name
                || drop.is_conditional_temporary()
            {
                return None;
            }
        }
        Some(())
    }

    fn bounded_named_borrow_call(&self, class: bool) -> Option<UnitExpressionId> {
        let inputs = self.inputs;
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || (!class && !self.unit(inputs.return_type))
        {
            return None;
        }
        let Item::Function {
            parameters,
            type_parameters,
            extension_receiver: None,
            ..
        } = inputs
            .parsed
            .ast()
            .items()
            .get(inputs.function_item?)
            .ok()?
            .payload()
        else {
            return None;
        };
        if !type_parameters.is_empty() || !inputs.substitutions.is_empty() {
            return None;
        }
        let [parameter] = parameters.as_slice() else {
            return None;
        };
        if !matches!(parameter.mode_marker, Some(ParameterModeMarker::Own(_))) {
            return None;
        }
        let [symbol] = inputs.parameters.as_slice() else {
            return None;
        };
        if inputs.modes.as_slice() != [ParameterMode::Value] {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let Statement::Block { elements } =
            inputs.parsed.ast().statements().get(body).ok()?.payload()
        else {
            return None;
        };
        let (&last, preceding) = elements.split_last()?;
        if !preceding.is_empty() && !class {
            return None;
        }
        let ty = self.symbol_type(*symbol)?;
        let supported_type = if class {
            self.class(ty)
                && inputs.typed.is_resource_type(ty) == Some(false)
                && matches!(inputs.typed.types().get(ty),
                    Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty()
                )
        } else {
            self.string(ty)
        };
        if !supported_type {
            return None;
        }
        let binding = if preceding.is_empty() {
            inputs
                .owned
                .bindings()
                .iter()
                .find(|b| b.symbol() == *symbol)
        } else {
            inputs.single_receiver_facts?.binding(inputs.owned, *symbol)
        }?;
        if binding.kind() != OwnershipBindingKind::Owned {
            return None;
        }
        if let [borrow, transfer] = elements.as_slice()
            && class
            && let Some(call) = self.named_class_borrow_then_move(*borrow, *transfer, *symbol, ty)
        {
            return Some(call);
        }
        if !self.unit(inputs.return_type) {
            return None;
        }
        let last =
            self.named_borrow_statement(last, *symbol, ty, class && !preceding.is_empty())?;
        if preceding.is_empty() {
            return self
                .single_named_borrow_evidence(last, *symbol, class)
                .then_some(last.0);
        }
        let index = inputs.drop_index?;
        // Each synchronous use must have its own source-qualified loan end.
        // Only the actual last one may retire the original owned argument.
        let calls = preceding
            .iter()
            .copied()
            .map(|statement| {
                self.named_borrow_statement(statement, *symbol, ty, true)
                    .map(|call| (call, false))
            })
            .chain(std::iter::once(Some((last, true))));
        for site in calls {
            let ((call, argument), final_use) = site?;
            let typed = inputs.typed.call(call)?;
            let UnitCallTarget::Declaration(declaration) = typed.target() else {
                return None;
            };
            let dispatch = inputs
                .source_plan
                .call_site(inputs.source_token, call)?
                .dispatch_key()?;
            if dispatch.target() != UnitCallableTarget::Declaration(declaration)
                || dispatch.is_specialized()
                || !inputs.function_ids.contains_key(dispatch)
                || inputs.owned.call_may_dispatch(call) != Some(true)
                || !inputs.owned.call_argument_completed(argument)
            {
                return None;
            }
            let loan = index.exact_call_loan(call, argument, inputs.owned.loans())?;
            if !Self::named_loan_matches(loan, *symbol) {
                return None;
            }
            let point = UnitDropPoint::CallReturn(call);
            let end_facts = inputs.owned.direct_call_loan_ends();
            let mut ends = index
                .direct_call_end_rows(point, end_facts)
                .iter()
                .filter_map(|&ordinal| end_facts.get(ordinal))
                .filter(|end| end.loan() == loan && end.point() == point);
            if ends.next().is_none_or(|end| end.preceding_drops() != 0) || ends.next().is_some() {
                return None;
            }
            let drop_facts = inputs.owned.drops();
            let mut drops = index
                .emission_rows(point, drop_facts)
                .iter()
                .filter_map(|&ordinal| drop_facts.get(ordinal))
                .filter(|drop| drop.target() == UnitDropTarget::Named(*symbol));
            if drops.next().is_some() != final_use || drops.next().is_some() {
                return None;
            }
        }
        Some(last.0)
    }

    /// A real last Borrow can be followed by moving the *same* concrete
    /// owner to the owning ABI. Unlike a borrow-only sequence, the producer
    /// must not drop the owner locally after ending the short loan.
    fn named_class_borrow_then_move(
        &self,
        borrow: lang_frontend::ast::StatementId,
        transfer: lang_frontend::ast::StatementId,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        ty: lang_frontend::type_checking::UnitTypeId,
    ) -> Option<UnitExpressionId> {
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        let (observe, observed) = self.named_borrow_statement(borrow, symbol, ty, false)?;
        let ast = inputs.parsed.ast();
        let Statement::Expression { expression } = ast.statements().get(transfer).ok()?.payload()
        else {
            return None;
        };
        let expression = *expression;
        let (call_root, return_expression) = if self.unit(inputs.return_type) {
            (expression, None)
        } else {
            let Expression::Return {
                value: Some(value), ..
            } = ast.expressions().get(expression).ok()?.payload()
            else {
                return None;
            };
            // Tail delivery via an explicit Return transports a different
            // obligation from a Unit sink, despite sharing the input move.
            if inputs.return_type != ty
                || inputs.typed.expression_falls_through(self.id(expression)) != Some(false)
                || self.expression_type(*value) != Some(ty)
            {
                return None;
            }
            (*value, Some(self.id(expression)))
        };
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(call_root).ok()?.payload()
        else {
            return None;
        };
        let [operand] = arguments.as_slice() else {
            return None;
        };
        if !type_arguments.is_empty()
            || operand.named_prefix.is_some()
            || operand.mode_marker.is_some()
            || !matches!(
                ast.expressions().get(*callee).ok()?.payload(),
                Expression::Name
            )
            || !matches!(
                ast.expressions().get(operand.value).ok()?.payload(),
                Expression::Name
            )
            || self.reference(operand.value) != Some(symbol)
        {
            return None;
        }
        let transfer = self.id(call_root);
        let moved = self.id(operand.value);
        let qualified_call = |id, argument| {
            let call = inputs.typed.call(id)?;
            let UnitCallTarget::Declaration(declaration) = call.target() else {
                return None;
            };
            let site = inputs.source_plan.call_site(inputs.source_token, id)?;
            let key = site.dispatch_key()?;
            (call.receiver().is_none()
                && !call.aborts()
                && inputs.typed.expression_falls_through(id) == Some(true)
                && call.result_source() == CallableResultSource::Owned
                && call.instance().type_arguments().is_empty()
                && site.delegation().is_empty()
                && !key.is_specialized()
                && key.target() == UnitCallableTarget::Declaration(declaration)
                && inputs.function_ids.contains_key(key)
                && inputs.owned.call_argument_completed(argument)
                && inputs.owned.call_may_dispatch(id) == Some(true))
            .then_some(call)
        };
        if !self.unit(self.c(qualified_call(observe, observed)?.return_type())) {
            return None;
        }
        let delivered = qualified_call(transfer, moved)?;
        if self.c(delivered.return_type()) != inputs.return_type {
            return None;
        }
        let [formal] = delivered.arguments() else {
            return None;
        };
        if formal.mode() != ParameterMode::Value
            || formal.argument_index() != 0
            || formal.parameter_index() != 0
            || formal.category() != ExpressionCategory::Place
            || formal.crosses_thread()
            || self.c(formal.parameter_type()) != ty
            || inputs.typed.expression_type(moved) != Some(ty)
        {
            return None;
        }

        let deliveries = inputs.owned.value_deliveries();
        let [delivery] = index.value_delivery_rows(transfer, deliveries) else {
            return None;
        };
        let delivery = deliveries.get(*delivery)?;
        if delivery.call() != transfer
            || delivery.argument() != moved
            || delivery.kind() != UnitValueDeliveryKind::Move
            || delivery
                .place()
                .is_none_or(|place| !place.is_root() || place.root() != symbol)
            || !index.value_delivery_rows(observe, deliveries).is_empty()
        {
            return None;
        }

        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(observe, observed, loans)?;
        let ends = inputs.owned.direct_call_loan_ends();
        let point = UnitDropPoint::CallReturn(observe);
        let [end] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let end = ends.get(*end)?;
        if !Self::named_loan_matches(loan, symbol)
            || index.call_loan_count(observe, loans) != 1
            || index.call_loan_count(transfer, loans) != 0
            || index.direct_call_end_count(observe, ends) != 1
            || index.direct_call_end_count(transfer, ends) != 0
            || end.loan() != loan
            || end.point() != point
            || end.preceding_drops() != 0
        {
            return None;
        }
        let cleanup = [point, UnitDropPoint::CallReturn(transfer)]
            .into_iter()
            .chain([observed, observe, moved, transfer].map(UnitDropPoint::AfterExpression))
            .chain(return_expression.into_iter().flat_map(|id| {
                [
                    UnitDropPoint::AfterExpression(id),
                    UnitDropPoint::ControlTransfer(id),
                ]
            }));
        cleanup
            .into_iter()
            .all(|at| {
                index.emission_rows(at, inputs.owned.drops()).is_empty()
                    && (at == point || index.direct_call_end_rows(at, ends).is_empty())
            })
            .then_some(transfer)
    }

    fn named_loan_matches(
        loan: &lang_frontend::ownership_checking::UnitLoanFact,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        loan.kind() == LoanKind::Shared
            && matches!(loan.target(),
            UnitLoanTarget::Place(place) if place.is_root() && place.root() == symbol)
    }

    fn single_named_borrow_evidence(
        &self,
        (call, argument): (UnitExpressionId, UnitExpressionId),
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        exact: bool,
    ) -> bool {
        let owned = self.inputs.owned;
        let mut loans = owned
            .loans()
            .iter()
            .filter(|loan| loan.call() == call && loan.argument() == argument);
        let Some(loan) = loans.next() else {
            return false;
        };
        if loans.next().is_some() || !Self::named_loan_matches(loan, symbol) {
            return false;
        }
        let point = UnitDropPoint::CallReturn(call);
        let mut ends = owned
            .direct_call_loan_ends()
            .iter()
            .filter(|end| end.loan() == loan && end.point() == point);
        let mut drops = owned
            .drops()
            .iter()
            .filter(|drop| drop.point() == point && drop.target() == UnitDropTarget::Named(symbol));
        ends.next().is_some()
            && drops.next().is_some()
            && (!exact || ends.next().is_none() && drops.next().is_none())
    }

    fn named_borrow_statement(
        &self,
        statement: lang_frontend::ast::StatementId,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        ty: lang_frontend::type_checking::UnitTypeId,
        allow_scalar: bool,
    ) -> Option<(UnitExpressionId, UnitExpressionId)> {
        let inputs = self.inputs;
        let Statement::Expression { expression } = inputs
            .parsed
            .ast()
            .statements()
            .get(statement)
            .ok()?
            .payload()
        else {
            return None;
        };
        let expressions = inputs.parsed.ast().expressions();
        let Expression::Call {
            callee, arguments, ..
        } = expressions.get(*expression).ok()?.payload()
        else {
            return None;
        };
        let id = self.id(*expression);
        let call = inputs.typed.call(id)?;
        let (argument, extra) = match (arguments.as_slice(), call.arguments()) {
            ([_], [only]) => (only, None),
            ([_, _], [first, second]) if allow_scalar => {
                // Descriptor storage order is not authority for either lexical
                // evaluation order or ABI order. Require two exact, distinct
                // original operands mapped to the Borrow and Value slots.
                let (borrow, value) = match (first.parameter_index(), second.parameter_index()) {
                    (0, 1) => (first, second),
                    (1, 0) => (second, first),
                    _ => return None,
                };
                if !matches!(
                    (borrow.argument_index(), value.argument_index()),
                    (0, 1) | (1, 0)
                ) {
                    return None;
                }
                (borrow, Some(value))
            }
            _ => return None,
        };
        let source = arguments.get(argument.argument_index())?.value;
        if !matches!(expressions.get(*callee).ok()?.payload(), Expression::Name)
            || !matches!(expressions.get(source).ok()?.payload(), Expression::Name)
            || self.reference(source) != Some(symbol)
        {
            return None;
        }
        if !matches!(call.target(), UnitCallTarget::Declaration(_))
            || call.receiver().is_some()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || !call.instance().type_arguments().is_empty()
            || !matches!(
                self.kind(self.c(call.return_type())),
                Some(UnitTypeKind::Builtin(BuiltinType::Int | BuiltinType::Unit))
            )
            || argument.mode() != ParameterMode::Borrow
            || (extra.is_none() && argument.argument_index() != 0)
            || argument.parameter_index() != 0
            || argument.category() != ExpressionCategory::Place
            || argument.crosses_thread()
            || self.c(argument.parameter_type()) != ty
            || inputs.typed.expression_type(self.id(source)) != Some(ty)
        {
            return None;
        }
        if let Some(operand) = extra {
            let value = arguments.get(operand.argument_index())?;
            let scalar = self.id(value.value);
            let int = inputs.typed.types().builtin(BuiltinType::Int)?;
            if value.mode_marker.is_some()
                || !matches!(
                    expressions.get(value.value).ok()?.payload(),
                    Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                )
                || operand.mode() != ParameterMode::Value
                || operand.category() != ExpressionCategory::Temporary
                || operand.crosses_thread()
                || self.c(operand.parameter_type()) != int
                || self.expression_type_of(scalar) != Some(int)
                || !inputs.owned.call_argument_completed(scalar)
            {
                return None;
            }
        }
        let site = inputs.source_plan.call_site(inputs.source_token, id)?;
        if site.dispatch_key().is_none() || !site.delegation().is_empty() {
            return None;
        }
        Some((id, self.id(source)))
    }

    pub(super) fn bounded_receiver_route(&self) -> bool {
        self.bounded_receiver_candidate().unwrap_or(false)
    }

    fn bounded_receiver_candidate(&self) -> Option<bool> {
        let inputs = self.inputs;
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let Item::Function {
            parameters,
            type_parameters,
            extension_receiver: None,
            ..
        } = inputs
            .parsed
            .ast()
            .items()
            .get(inputs.function_item?)
            .ok()?
            .payload()
        else {
            return None;
        };
        if !type_parameters.is_empty() || !inputs.substitutions.is_empty() {
            return None;
        }
        let [parameter] = parameters.as_slice() else {
            return None;
        };
        if !matches!(parameter.mode_marker, Some(ParameterModeMarker::Own(_))) {
            return None;
        }
        let [symbol] = inputs.parameters.as_slice() else {
            return None;
        };
        if inputs.modes.as_slice() != [ParameterMode::Value] {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let Statement::Block { elements } =
            inputs.parsed.ast().statements().get(body).ok()?.payload()
        else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = inputs
            .parsed
            .ast()
            .statements()
            .get(*statement)
            .ok()?
            .payload()
        else {
            return None;
        };
        let expressions = inputs.parsed.ast().expressions();
        let Expression::Call {
            callee, arguments, ..
        } = expressions.get(*expression).ok()?.payload()
        else {
            return None;
        };
        let Expression::Member {
            receiver: source,
            safe: false,
            ..
        } = expressions.get(*callee).ok()?.payload()
        else {
            return None;
        };
        if !matches!(expressions.get(*source).ok()?.payload(), Expression::Name)
            || self.reference(*source) != Some(*symbol)
        {
            return None;
        }
        let ty = self.symbol_type(*symbol)?;
        if !self.class(ty)
            || !matches!(self.kind(ty), Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
            || inputs.typed.is_resource_type(ty) != Some(false)
        {
            return None;
        }
        let binding = if let Some(index) = inputs.single_receiver_facts {
            index.binding(inputs.owned, *symbol)
        } else {
            inputs
                .owned
                .bindings()
                .iter()
                .find(|b| b.symbol() == *symbol)
        }?;
        if binding.kind() != OwnershipBindingKind::Owned {
            return None;
        }
        let id = self.id(*expression);
        let call = inputs.typed.call(id)?;
        let receiver = call.receiver()?;
        if !self.receiver_arguments_fit(arguments, call)?
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || !call.instance().type_arguments().is_empty()
            || !matches!(
                self.kind(self.c(call.return_type())),
                Some(UnitTypeKind::Builtin(
                    BuiltinType::Int | BuiltinType::Boolean | BuiltinType::Unit
                ))
            )
            || receiver.mode() != ParameterMode::Borrow
            || self.c(receiver.ty()) != ty
            || receiver.origin() != UnitCallReceiverOrigin::Expression(self.id(*source))
        {
            return None;
        }
        let site = inputs.source_plan.call_site(inputs.source_token, id)?;
        if site.dispatch_key().is_none() || !site.delegation().is_empty() {
            return None;
        }
        let fact = inputs.single_receiver_facts.map_or_else(
            || inputs.owned.receiver_fact(id),
            |facts| facts.receiver(inputs.owned, id),
        )?;
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        if fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.source() != receiver.origin()
            || fact.receiver_type() != receiver.ty()
            || fact.is_receiver_reservation()
            || fact.activation_point().is_some()
            || !place.is_root()
            || place.root() != *symbol
        {
            return None;
        }
        let point = UnitDropPoint::CallReturn(id);
        let exact_end = |end: &lang_frontend::ownership_checking::UnitReceiverCallReturnEndFact| {
            end.receiver() == fact && end.point() == point
        };
        Some(if let Some(index) = inputs.single_receiver_facts {
            index.has_end(inputs.owned, id, exact_end)
                && index.has_named_drop(inputs.owned, id, *symbol)
        } else {
            inputs
                .owned
                .receiver_call_return_ends()
                .iter()
                .any(exact_end)
                && inputs.owned.drops().iter().any(|drop| {
                    drop.point() == point && drop.target() == UnitDropTarget::Named(*symbol)
                })
        })
    }

    /// A constructed temporary can be lent to the already planned concrete
    /// generic function, then retired only by its own normal End and Drop.
    pub(super) fn bounded_constructed_generic_borrow(&self) -> Option<()> {
        use lang_frontend::{
            ownership_checking::ConstructionRootKind, type_checking::UnitConstructionTarget,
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
        let [statement] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = ast.statements().get(*statement).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call {
            callee, arguments, ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        ) {
            return None;
        }
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let (call, operand) = (self.id(*expression), self.id(argument.value));
        let descriptor = inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        let [concrete] = descriptor.instance().type_arguments() else {
            return None;
        };
        let ty = self.c(*concrete);
        let [slot] = descriptor.arguments() else {
            return None;
        };
        if descriptor.receiver().is_some()
            || descriptor.aborts()
            || descriptor.result_source() != CallableResultSource::Owned
            || !self.unit(self.c(descriptor.return_type()))
            || !self.closed_nonresource_class(ty)
            || self.expression_type(argument.value) != Some(ty)
            || slot.argument_index() != 0
            || slot.parameter_index() != 0
            || slot.mode() != ParameterMode::Borrow
            || slot.category() != ExpressionCategory::Temporary
            || self.c(slot.parameter_type()) != ty
            || slot.crosses_thread()
            || inputs.typed.expression_category(operand) != Some(ExpressionCategory::Temporary)
            || inputs.typed.expression_falls_through(operand) != Some(true)
            || inputs.typed.expression_falls_through(call) != Some(true)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(operand)
        {
            return None;
        }
        let constructor = inputs.typed.construction(operand)?;
        let UnitConstructionTarget::Nominal(owner) = constructor.target() else {
            return None;
        };
        let plan = inputs.unique_construction_plan(operand)?;
        let root = plan.root_obligation()?;
        if !matches!(self.kind(ty), Some(UnitTypeKind::Nominal { declaration, .. }) if *declaration == owner)
            || self.c(constructor.result_type()) != ty
            || plan.target() != constructor.target()
            || plan.terminating_operand().is_some()
            || self.c(root.result_type()) != ty
            || root.construction() != operand
            || root.kind() != ConstructionRootKind::HeapOwner
        {
            return None;
        }
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let key = site.dispatch_key()?;
        if !site.delegation().is_empty()
            || key.target() != UnitCallableTarget::Declaration(target)
            || key.type_arguments() != [ty]
            || key.static_self().is_some()
            || !key.callable_arguments().is_empty()
            || !inputs.function_ids.contains_key(key)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(call, operand, loans)?;
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let drops = inputs.owned.drops();
        let [end] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let [drop] = index.emission_rows(point, drops) else {
            return None;
        };
        let (end, drop) = (ends.get(*end)?, drops.get(*drop)?);
        (index.call_loan_count(call, loans) == 1
            && index.direct_call_end_count(call, ends) == 1
            && loan.kind() == LoanKind::Shared
            && loan.target() == &UnitLoanTarget::Temporary(operand)
            && end.point() == point
            && end.loan() == loan
            && end.preceding_drops() == 0
            && end.preceding_call_loan_ends() == 0
            && drop.point() == point
            && drop.target() == UnitDropTarget::Temporary(operand)
            && drop.value_origin() == ast.expressions().get(argument.value).ok()?.span()
            && !drop.is_conditional_temporary())
        .then_some(())
    }

    pub(super) fn bounded_temporary_call(&self) -> Option<UnitExpressionId> {
        let inputs = self.inputs;
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let Item::Function {
            parameters,
            type_parameters,
            extension_receiver: None,
            ..
        } = inputs
            .parsed
            .ast()
            .items()
            .get(inputs.function_item?)
            .ok()?
            .payload()
        else {
            return None;
        };
        if !type_parameters.is_empty() || !inputs.substitutions.is_empty() {
            return None;
        }
        if !parameters.is_empty() || !inputs.parameters.is_empty() || !inputs.modes.is_empty() {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let Statement::Block { elements } =
            inputs.parsed.ast().statements().get(body).ok()?.payload()
        else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = inputs
            .parsed
            .ast()
            .statements()
            .get(*statement)
            .ok()?
            .payload()
        else {
            return None;
        };
        let expressions = inputs.parsed.ast().expressions();
        let Expression::Call {
            callee, arguments, ..
        } = expressions.get(*expression).ok()?.payload()
        else {
            return None;
        };
        if arguments.is_empty()
            || !matches!(expressions.get(*callee).ok()?.payload(), Expression::Name)
        {
            return None;
        }
        let id = self.id(*expression);
        let call = inputs.typed.call(id)?;
        if call.arguments().len() != arguments.len()
            || !matches!(call.target(), UnitCallTarget::Declaration(_))
            || call.receiver().is_some()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || !call.instance().type_arguments().is_empty()
            || !matches!(
                self.kind(self.c(call.return_type())),
                Some(UnitTypeKind::Builtin(BuiltinType::Int | BuiltinType::Unit))
            )
        {
            return None;
        }
        // Parameter slots form a complete permutation; evaluation remains source ordered.
        let mut parameters = call
            .arguments()
            .iter()
            .map(|a| a.parameter_index())
            .collect::<Vec<_>>();
        parameters.sort_unstable();
        if parameters != (0..arguments.len()).collect::<Vec<_>>() {
            return None;
        }
        for (index, source) in arguments.iter().enumerate() {
            let source = source.value;
            let Expression::String { parts, .. } = expressions.get(source).ok()?.payload() else {
                return None;
            };
            let ty = inputs.typed.expression_type(self.id(source))?;
            let argument = call.arguments().get(index)?;
            if !parts.iter().all(|part| matches!(part, StringPart::Text(_)))
                || !self.string(ty)
                || argument.mode() != ParameterMode::Borrow
                || argument.argument_index() != index
                || argument.category() != ExpressionCategory::Temporary
                || argument.crosses_thread()
                || self.c(argument.parameter_type()) != ty
            {
                return None;
            }
            let source = self.id(source);
            let loans = inputs.owned.loans();
            let fact = match inputs.drop_index {
                Some(index) => index.exact_call_loan(id, source, loans)?,
                None => {
                    let mut facts = loans
                        .iter()
                        .filter(|f| f.call() == id && f.argument() == source);
                    let fact = facts.next()?;
                    if facts.next().is_some() {
                        return None;
                    }
                    fact
                }
            };
            if fact.kind() != LoanKind::Shared
                || fact.target() != &UnitLoanTarget::Temporary(source)
            {
                return None;
            }
            let point = UnitDropPoint::CallReturn(id);
            let ends = inputs.owned.direct_call_loan_ends();
            let drops = inputs.owned.drops();
            let end_matches =
                |end: &lang_frontend::ownership_checking::UnitDirectCallLoanEndFact| {
                    end.loan() == fact && end.point() == point
                };
            let drop_matches = |drop: &lang_frontend::ownership_checking::UnitDropFact| {
                drop.point() == point && drop.target() == UnitDropTarget::Temporary(source)
            };
            let proof = match inputs.drop_index {
                Some(index) => {
                    index
                        .direct_call_end_rows(point, ends)
                        .iter()
                        .filter_map(|&ordinal| ends.get(ordinal))
                        .any(end_matches)
                        && index
                            .emission_rows(point, drops)
                            .iter()
                            .filter_map(|&ordinal| drops.get(ordinal))
                            .any(drop_matches)
                }
                None => ends.iter().any(end_matches) && drops.iter().any(drop_matches),
            };
            if !proof {
                return None;
            }
        }
        let site = inputs.source_plan.call_site(inputs.source_token, id)?;
        if site.dispatch_key().is_none() || !site.delegation().is_empty() {
            return None;
        }
        Some(id)
    }
}

pub(in crate::ssa::refine) fn bounded_named_call(
    inputs: &super::RefineInputs<'_>,
) -> Option<UnitExpressionId> {
    super::query_checker(inputs).bounded_named_call()
}

pub(in crate::ssa::refine) fn bounded_temporary_call(
    inputs: &super::RefineInputs<'_>,
) -> Option<UnitExpressionId> {
    super::query_checker(inputs).bounded_temporary_call()
}

mod when;
