//! Narrow migration of the ordinary owned String.lines() Array provider
//! with two explicit returns and one exhaustion. This proves the exact
//! existing cleanup rows; it does not change iteration or return emission.
use super::Checker;
use crate::ssa::refine::RefineBody;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitDropFact, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action, UnitIterationExitKind, UnitIterationExitPlan,
        UnitIterationOwnershipPlan, UnitIterationSourceAccess, UnitLoanTarget,
        UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::{Expression, Item, NameMarker, PrefixOperator, Statement, VariableKind},
    source::Span,
    type_checking::{
        BuiltinType, CallableResultSource, IntrinsicTypeConstructor, IterationProvider,
        ParameterMode, SequentialContainerKind, UnitCallDescriptor, UnitCallReceiverOrigin,
        UnitCallTarget, UnitCallableTarget, UnitExpressionId, UnitSequentialIterationBinding,
        UnitStatementId, UnitTypeId, UnitTypeKind,
    },
};

type Transfer = ((UnitExpressionId, UnitExpressionId), UnitDropFact);

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn record_lines_explicit_returns(
        &mut self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
    ) -> bool {
        let Some(rows) = self.lines_explicit_returns(statement, plan) else {
            return false;
        };
        // Reject ambiguity before writing either edge. The prior generic
        // propagation path remains independent and unmodified.
        if rows.iter().any(|(key, row)| {
            self.scoped_transfer_drops
                .get(key)
                .is_some_and(|prior| prior != row)
        }) {
            return false;
        }
        self.scoped_transfer_drops.extend(rows);
        true
    }

    fn lines_explicit_returns(
        &self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
    ) -> Option<[Transfer; 2]> {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let ast = inputs.parsed.ast();
        let string = typed.types().builtin(BuiltinType::String)?;
        let int = typed.types().builtin(BuiltinType::Int)?;
        let boolean = typed.types().builtin(BuiltinType::Boolean)?;
        let RefineBody::Block(block) = inputs.body else {
            return None;
        };
        let [note] = inputs.parameters.as_slice() else {
            return None;
        };
        if inputs.function_item.is_none()
            || inputs.function_owner.is_some()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.return_type != string
            || inputs.modes != [ParameterMode::Borrow]
            || note.source_unit() != inputs.source_unit
            || self.symbol_type(*note) != Some(string)
            || inputs.owned.binding_kind(*note) != Some(OwnershipBindingKind::Shared)
        {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(block).ok()?.payload() else {
            return None;
        };
        let [loop_stmt, fallback] = elements.as_slice() else {
            return None;
        };
        if *loop_stmt != statement {
            return None;
        }
        let (fallback_return, empty) = self.lines_return(*fallback)?;
        if self.lines_expression_text(empty)? != "\"\""
            || self.expression_type(empty) != Some(string)
            || typed.expression_falls_through(self.id(fallback_return)) != Some(false)
        {
            return None;
        }
        let Statement::For { source, body, .. } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let source_id = self.id(*source);
        let for_id = UnitStatementId::new(inputs.source_unit, statement);
        let descriptor = plan.descriptor();
        let UnitSequentialIterationBinding::Name(row) = descriptor.binding() else {
            return None;
        };
        if plan.source_access() != UnitIterationSourceAccess::Temporary
            || plan.source() != Some(&UnitLoanTarget::Temporary(source_id))
            || descriptor.statement() != for_id
            || descriptor.source() != source_id
            || descriptor.provider()
                != IterationProvider::Sequential(SequentialContainerKind::Array)
            || descriptor.element_type() != string
            || self.expression_type(*source) != Some(descriptor.source_type())
            || !matches!(typed.types().get(descriptor.source_type()),Some(UnitTypeKind::Intrinsic{constructor:IntrinsicTypeConstructor::Array,arguments}) if arguments.as_slice()==[string])
            || row.source_unit() != inputs.source_unit
            || self.symbol_type(*row) != Some(string)
            || inputs.owned.binding_kind(*row) != Some(OwnershipBindingKind::Shared)
        {
            return None;
        }
        let [binding] = plan.bindings() else {
            return None;
        };
        if binding.symbol() != *row || binding.kind() != OwnershipBindingKind::Shared {
            return None;
        }
        let lines = self.lines_direct_call(*source, Some("lines"))?;
        if lines.return_type() != descriptor.source_type() || !lines.arguments().is_empty() {
            return None;
        }
        self.lines_receiver(lines, *note, string, true)?;
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [raw_stmt, guard_stmt, env_stmt, tail_stmt] = elements.as_slice() else {
            return None;
        };
        let (raw_at, trim) = self.lines_local(*raw_stmt, VariableKind::Val)?;
        let (env_at, initial) = self.lines_local(*env_stmt, VariableKind::Var)?;
        let guard = self.lines_statement_expression(*guard_stmt)?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = ast.expressions().get(guard).ok()?.payload()
        else {
            return None;
        };
        if self.expression_type(*condition) != Some(boolean)
            || typed.expression_falls_through(self.id(*condition)) != Some(true)
            || self.condition_outcomes(*condition) != (true, true)
        {
            return None;
        }
        let Expression::Prefix {
            operator: PrefixOperator::Not,
            operand: starts,
            ..
        } = ast.expressions().get(*condition).ok()?.payload()
        else {
            return None;
        };
        // The authored unbraced return is a direct Expression statement;
        // a braced control body must still contain exactly one statement.
        let early_stmt = match ast.statements().get(*then_branch).ok()?.payload() {
            Statement::Expression { .. } => *then_branch,
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                let [only] = elements.as_slice() else {
                    return None;
                };
                *only
            }
            _ => return None,
        };
        let (early, raw_return) = self.lines_return(early_stmt)?;
        let (late, tail) = self.lines_return(*tail_stmt)?;
        let raw = self.reference(raw_return)?;
        if !self.lines_local_identity(raw, raw_at, string)
            || self.expression_type(raw_return) != Some(string)
            || typed.expression_falls_through(self.id(early)) != Some(false)
            || typed.expression_falls_through(self.id(late)) != Some(false)
        {
            return None;
        }
        let trim_call = self.lines_direct_call(trim, Some("trim"))?;
        if trim_call.return_type() != string || !trim_call.arguments().is_empty() {
            return None;
        }
        self.lines_receiver(trim_call, *row, string, false)?;
        let starts_call = self.lines_direct_call(*starts, Some("startsWith"))?;
        let [guard_arg] = starts_call.arguments() else {
            return None;
        };
        let Expression::Call {
            arguments: marks, ..
        } = ast.expressions().get(*starts).ok()?.payload()
        else {
            return None;
        };
        let [mark] = marks.as_slice() else {
            return None;
        };
        if guard_arg.argument_index() != 0
            || guard_arg.parameter_index() != 0
            || guard_arg.mode() != ParameterMode::Borrow
            || guard_arg.parameter_type() != string
            || mark.named_prefix.is_some()
            || mark.mode_marker.is_some()
            || self.lines_expression_text(mark.value)? != "\":\""
            || starts_call.return_type() != boolean
        {
            return None;
        }
        self.lines_receiver(starts_call, raw, string, false)?;

        let init = self.lines_direct_call(initial, None)?;
        let map = init.return_type();
        if init.receiver().is_some()
            || !init.arguments().is_empty()
            || !matches!(typed.types().get(map),Some(UnitTypeKind::Intrinsic{constructor:IntrinsicTypeConstructor::MutableMap,arguments}) if arguments.as_slice()==[string,int])
        {
            return None;
        }
        let call = self.lines_direct_call(tail, None)?;
        let [shared, exclusive] = call.arguments() else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(tail).ok()?.payload() else {
            return None;
        };
        let [a, b] = arguments.as_slice() else {
            return None;
        };
        let env = self.reference(b.value)?;
        if call.receiver().is_some()
            || call.return_type() != string
            || self.reference(a.value) != Some(raw)
            || !self.lines_local_identity(env, env_at, map)
            || env == raw
            || env == *note
            || env == *row
            || raw == *row
            || raw == *note
            || a.named_prefix.is_some()
            || b.named_prefix.is_some()
            || a.mode_marker.is_some()
            || b.mode_marker.is_none()
            || (
                shared.argument_index(),
                shared.parameter_index(),
                shared.mode(),
                shared.parameter_type(),
            ) != (0, 0, ParameterMode::Borrow, string)
            || (
                exclusive.argument_index(),
                exclusive.parameter_index(),
                exclusive.mode(),
                exclusive.parameter_type(),
            ) != (1, 1, ParameterMode::Inout, map)
        {
            return None;
        }
        let call_id = self.id(tail);
        self.lines_tail_cleanup(
            call_id,
            [
                (self.id(a.value), raw, raw_at),
                (self.id(b.value), env, env_at),
            ],
        )?;
        let exits = plan.exits();
        if exits.len() != 3 {
            return None;
        }
        let early_id = self.id(early);
        let late_id = self.id(late);
        let source_at = ast.expressions().get(*source).ok()?.span();
        let early_drop = self.lines_provider_exit(
            exits,
            (
                UnitIterationExitKind::Return(early_id),
                UnitDropPoint::ControlTransfer(early_id),
            ),
            (for_id, *row, source_id, source_at),
        )?;
        let late_drop = self.lines_provider_exit(
            exits,
            (
                UnitIterationExitKind::Return(late_id),
                UnitDropPoint::ControlTransfer(late_id),
            ),
            (for_id, *row, source_id, source_at),
        )?;
        self.lines_provider_exit(
            exits,
            (
                UnitIterationExitKind::Exhaustion,
                UnitDropPoint::LoopExit(for_id),
            ),
            (for_id, *row, source_id, source_at),
        )?;
        Some([
            ((early_id, source_id), early_drop),
            ((late_id, source_id), late_drop),
        ])
    }

    fn lines_expression_text(&self, id: ExpressionId) -> Option<&str> {
        self.inputs
            .sources
            .slice(self.inputs.parsed.ast().expressions().get(id).ok()?.span())
            .ok()
    }
    fn lines_statement_expression(&self, id: StatementId) -> Option<ExpressionId> {
        let Statement::Expression { expression } = self
            .inputs
            .parsed
            .ast()
            .statements()
            .get(id)
            .ok()?
            .payload()
        else {
            return None;
        };
        Some(*expression)
    }
    fn lines_return(&self, id: StatementId) -> Option<(ExpressionId, ExpressionId)> {
        let expression = self.lines_statement_expression(id)?;
        let Expression::Return {
            value: Some(value), ..
        } = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .ok()?
            .payload()
        else {
            return None;
        };
        Some((expression, *value))
    }
    fn lines_local(&self, id: StatementId, wanted: VariableKind) -> Option<(Span, ExpressionId)> {
        let ast = self.inputs.parsed.ast();
        let Statement::LocalVariable { declaration } = ast.statements().get(id).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(at),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (*kind == wanted).then_some((*at, *initializer))
    }
    fn lines_local_identity(&self, root: UnitSymbolId, at: Span, ty: UnitTypeId) -> bool {
        let inputs = self.inputs;
        let Some(source) = inputs
            .names
            .names()
            .source_units()
            .get(root.source_unit().index())
        else {
            return false;
        };
        let Some(symbol) = source.resolution().symbols().get(root.symbol().index()) else {
            return false;
        };
        root.source_unit() == inputs.source_unit
            && source.source_unit() == inputs.source_unit
            && symbol.id() == root.symbol()
            && symbol.kind() == SymbolKind::Variable
            && !symbol.is_synthetic()
            && symbol.span() == at
            && at.source_id() == inputs.span.source_id()
            && self.symbol_type(root) == Some(ty)
            && inputs
                .owned
                .formed_owned_locals()
                .binary_search(&root)
                .is_ok()
    }
    /// The actual planned ordinary call, rather than a spelling-only match.
    /// For text extensions require canonical registered standard source key
    /// and exact standard name. Ordinary same-source direct calls are selected
    /// by typed dispatch identity, never by fixture helper names.
    fn lines_direct_call(
        &self,
        id: ExpressionId,
        standard_name: Option<&str>,
    ) -> Option<&UnitCallDescriptor> {
        let inputs = self.inputs;
        let expression = self.id(id);
        let call = inputs.typed.call(expression)?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return None;
        };
        let key = inputs
            .source_plan
            .call_site(inputs.source_token, expression)?;
        let dispatch = key.dispatch_key()?;
        if call.expression() != expression
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || !call.instance().type_arguments().is_empty()
            || !key.delegation().is_empty()
            || dispatch.target() != UnitCallableTarget::Declaration(target)
            || dispatch.is_specialized()
            || !inputs.function_ids.contains_key(dispatch)
            || inputs.owned.call_may_dispatch(expression) != Some(true)
        {
            return None;
        }
        let names = inputs.names.names();
        let decl = names.index().declarations().get(target.index())?;
        let src = names
            .index()
            .source_units()
            .get(decl.source_unit().index())?;
        if decl.id() != target
            || decl.kind() != SymbolKind::Function
            || src.id() != decl.source_unit()
            || decl.name_span().source_id() != src.source_id()
        {
            return None;
        }
        if let Some(name) = standard_name {
            if inputs.sources.slice(decl.name_span()).ok()? != name
                || decl.source_unit() == inputs.source_unit
                || src.key().root()?.as_str() != "koven-std"
                || src.key().logical_path()?.as_str() != "koven/text/text.ko"
            {
                return None;
            }
        } else if decl.source_unit() != inputs.source_unit
            || src.source_id() != inputs.span.source_id()
        {
            return None;
        }
        Some(call)
    }
    fn lines_receiver(
        &self,
        call: &UnitCallDescriptor,
        owner: UnitSymbolId,
        string: UnitTypeId,
        require_end: bool,
    ) -> Option<()> {
        let inputs = self.inputs;
        let receiver = call.receiver()?;
        let UnitCallReceiverOrigin::Expression(operand) = receiver.origin() else {
            return None;
        };
        if receiver.mode() != ParameterMode::Borrow
            || receiver.ty() != string
            || receiver.is_qualified_super()
            || operand.source_unit() != inputs.source_unit
            || self.reference(operand.expression()) != Some(owner)
        {
            return None;
        }
        let index = inputs.single_receiver_facts?;
        let fact = index.receiver(inputs.owned, call.expression())?;
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        if fact.source() != receiver.origin()
            || fact.receiver_type() != string
            || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.is_receiver_reservation()
            || fact.activation_point().is_some()
            || !place.is_root()
            || place.root() != owner
        {
            return None;
        }
        if require_end
            && index
                .unique_call_return_end(inputs.owned, call.expression())?
                .receiver()
                != fact
        {
            return None;
        }
        Some(())
    }
    fn lines_tail_cleanup(
        &self,
        call: UnitExpressionId,
        [(a, raw, raw_at), (b, env, env_at)]: [(UnitExpressionId, UnitSymbolId, Span); 2],
    ) -> Option<()> {
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        let loans = inputs.owned.loans();
        if index.call_loan_count(call, loans) != 2 {
            return None;
        }
        let shared = index.exact_call_loan(call, a, loans)?;
        let exclusive = index.exact_call_loan(call, b, loans)?;
        for (loan, kind, root) in [
            (shared, LoanKind::Shared, raw),
            (exclusive, LoanKind::Exclusive, env),
        ] {
            let UnitLoanTarget::Place(place) = loan.target() else {
                return None;
            };
            if loan.kind() != kind
                || loan.call() != call
                || !place.is_root()
                || place.root() != root
            {
                return None;
            }
        }
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let [ordinal] = index.direct_call_end_rows_for_call(call, ends) else {
            return None;
        };
        let end = ends.get(*ordinal)?;
        if end.loan() != shared
            || end.point() != point
            || end.preceding_drops() != 0
            || end.preceding_call_loan_ends() != 0
        {
            return None;
        }
        let drops = inputs.owned.drops();
        let [first, second] = index.emission_rows(point, drops) else {
            return None;
        };
        for (ordinal, root, at) in [(*first, raw, raw_at), (*second, env, env_at)] {
            let row = drops.get(ordinal)?;
            if row.point() != point
                || row.target() != UnitDropTarget::Named(root)
                || row.value_origin() != at
                || row.is_conditional_temporary()
            {
                return None;
            }
        }
        Some(())
    }
    fn lines_provider_exit(
        &self,
        exits: &[UnitIterationExitPlan],
        (kind, point): (UnitIterationExitKind, UnitDropPoint),
        (provider, row, source, at): (UnitStatementId, UnitSymbolId, UnitExpressionId, Span),
    ) -> Option<UnitDropFact> {
        let mut matching = exits
            .iter()
            .filter(|exit| exit.kind() == kind && exit.point() == point);
        let exit = matching.next()?;
        if matching.next().is_some() {
            return None;
        }
        let drop = lines_action_drop(kind, point, (provider, row, source, at), exit.actions())?;
        let inputs = self.inputs;
        let facts = inputs.owned.drops();
        let [ordinal] = inputs.drop_index?.emission_rows(point, facts) else {
            return None;
        };
        if facts.get(*ordinal) != Some(&drop) {
            return None;
        }
        Some(drop)
    }
}

// Keep the actual provider action authentication independently testable,
// including identity and ordering. The production caller also checks the
// exact unique published ordinary Drop ordinal at the same point.
fn lines_action_drop(
    kind: UnitIterationExitKind,
    point: UnitDropPoint,
    (provider, row, source, at): (UnitStatementId, UnitSymbolId, UnitExpressionId, Span),
    actions: &[Action],
) -> Option<UnitDropFact> {
    let drop = match (kind, actions) {
        (
            UnitIterationExitKind::Return(_),
            [
                Action::EndBinding { statement, symbol },
                Action::EndElement(element),
                Action::FinishProvider(finish),
                Action::EndSource(end),
                Action::Drop(drop),
            ],
        ) if (*statement, *symbol, *element, *finish, *end)
            == (provider, row, provider, provider, provider) =>
        {
            drop
        }
        (
            UnitIterationExitKind::Exhaustion,
            [
                Action::FinishProvider(finish),
                Action::EndSource(end),
                Action::Drop(drop),
            ],
        ) if (*finish, *end) == (provider, provider) => drop,
        _ => return None,
    };

    (drop.point() == point
        && drop.target() == UnitDropTarget::Temporary(source)
        && drop.value_origin() == at
        && !drop.is_conditional_temporary())
    .then_some(*drop)
}

#[cfg(test)]
pub(in crate::ssa) fn assert_lines_action_mutations(plan: &UnitIterationOwnershipPlan, at: Span) {
    let descriptor = plan.descriptor();
    let UnitSequentialIterationBinding::Name(row) = descriptor.binding() else {
        panic!("actual narrow binding");
    };
    let key = (descriptor.statement(), *row, descriptor.source(), at);
    let [first, second, third] = plan.exits() else {
        panic!("actual three original exits");
    };
    for (exit, other) in [(first, second), (second, third), (third, first)] {
        let kind = exit.kind();
        let point = exit.point();
        assert!(lines_action_drop(kind, point, key, exit.actions()).is_some());
        let mut reversed = exit.actions().to_vec();
        reversed.swap(0, 1);
        assert!(lines_action_drop(kind, point, key, &reversed).is_none());
        let mut foreign = exit.actions().to_vec();
        *foreign.last_mut().unwrap() = other.actions().last().unwrap().clone();
        assert!(lines_action_drop(kind, point, key, &foreign).is_none());
    }
}
