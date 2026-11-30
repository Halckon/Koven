//! Exact lexical closure followed by a genuine own sink and bare Return.
use super::*;
use crate::ownership_checking::UnitIterationOwnershipPlan;
#[derive(Clone, Copy)]
pub(super) struct Site {
    pub(super) local: [StatementId; 2],
    pub(super) condition: UnitSymbolId,
    pub(super) jump: UnitExpressionId,
    pub(super) control: UnitExpressionId,
    pub(super) body: UnitStatementId,
    pub(super) early: UnitExpressionId,
    operand: ExpressionId,
}

pub(super) fn shape(
    checker: &Checker<'_>,
    provider: UnitStatementId,
    body: StatementId,
    elements: &[StatementId],
) -> Option<Site> {
    let [scope, control] = elements else {
        return None;
    };
    let ast = checker.parsed.ast();
    let statement = |id| ast.statements().get(id).ok().map(|row| row.payload());
    let expression = |id| ast.expressions().get(id).ok().map(|row| row.payload());
    let Statement::Block { elements } = statement(*scope)? else {
        return None;
    };
    let [binding, read] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression {
        expression: condition,
    } = statement(*control)?
    else {
        return None;
    };
    let control = checker.unit_expression(*condition);
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = expression(*condition)?
    else {
        return None;
    };
    let place = ast.expressions().get(*condition).ok()?;
    if !matches!(place.payload(), Expression::Name)
        || checker
            .typed
            .expression_type(checker.unit_expression(*condition))
            .and_then(|ty| checker.typed.types().get(ty))
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
    {
        return None;
    }
    let condition = checker.reference_symbol(place.span())?;
    let Statement::ControlBody { elements } = statement(*then_branch)? else {
        return None;
    };
    let [early, jumped] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression: early } = statement(*early)? else {
        return None;
    };
    let Expression::Call {
        arguments,
        type_arguments,
        ..
    } = expression(*early)?
    else {
        return None;
    };
    let [operand] = arguments.as_slice() else {
        return None;
    };
    if !type_arguments.is_empty()
        || operand.named_prefix.is_some()
        || operand.mode_marker.is_some()
        || !matches!(expression(operand.value)?, Expression::Name)
    {
        return None;
    }
    let Statement::Expression { expression: jumped } = statement(*jumped)? else {
        return None;
    };
    if !matches!(expression(*jumped)?, Expression::Return { value: None, .. }) {
        return None;
    }
    Some(Site {
        local: [*binding, *read],
        condition,
        control,
        jump: checker.unit_expression(*jumped),
        body: UnitStatementId::new(provider.source_unit(), body),
        early: checker.unit_expression(*early),
        operand: operand.value,
    })
}

impl Site {
    pub(super) fn confirm_sink(
        self,
        checker: &Checker<'_>,
        owner: UnitSymbolId,
        sink: UnitExpressionId,
    ) -> Option<()> {
        let early = checker.typed.call(self.early)?;
        let tail = checker.typed.call(sink)?;
        (self.early != sink
            && early.target() == tail.target()
            && early.instance().type_arguments().is_empty()
            && early.receiver().is_none()
            && !early.aborts()
            && early.arguments() == tail.arguments()
            && checker
                .place(self.operand)
                .ok()
                .flatten()
                .is_some_and(|p| p.is_root() && p.root() == owner))
        .then_some(())
    }

    pub(super) fn observed(
        self,
        checker: &Checker<'_>,
        site: super::Site,
        body: bool,
        plan: &UnitIterationOwnershipPlan,
        moves: &BTreeMap<(UnitExpressionId, UnitSymbolId), usize>,
        dropped_owners: &BTreeSet<UnitSymbolId>,
    ) -> bool {
        use UnitIterationCleanupAction as Act;
        use UnitIterationExitKind as Exit;
        let for_id = site.statement;
        let edge = |kind, point, actions: &[Act]| {
            plan.exits().iter().any(|exit| {
                exit.kind() == kind && exit.point() == point && exit.actions() == actions
            })
        };
        let moves_owner = |sink| {
            checker.entered_calls.contains(&sink)
                && checker.call_dispatch.get(&sink) == Some(&true)
                && moves.get(&(sink, site.owner)) == Some(&1)
        };
        body && moves_owner(site.sink)
            && moves_owner(self.early)
            && !dropped_owners.contains(&site.owner)
            && plan.exits().len() == 3
            && edge(
                Exit::Return(self.jump),
                UnitDropPoint::ControlTransfer(self.jump),
                &[
                    Act::EndElement(for_id),
                    Act::FinishProvider(for_id),
                    Act::EndSource(for_id),
                ],
            )
            && edge(
                Exit::Fallthrough,
                UnitDropPoint::AfterStatement(self.body),
                &[Act::EndElement(for_id)],
            )
            && edge(
                Exit::Exhaustion,
                UnitDropPoint::LoopExit(for_id),
                &[Act::FinishProvider(for_id), Act::EndSource(for_id)],
            )
    }
}
