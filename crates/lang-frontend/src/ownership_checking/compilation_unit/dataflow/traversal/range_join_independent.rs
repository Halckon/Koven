//! The exact asymmetric owner arm of a continuing lexical Range join.
use super::super::{ActiveLoan, ActiveLoanOwner, ActiveLoanTarget};
use super::*;
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        LoanKind, UnitValueDeliveryFact, UnitValueDeliveryKind,
        borrow_result::{ClosedRangeJoinContinuingMove, ClosedRangeJoinTerminalMove},
    },
    source::Span,
    type_checking::{
        BuiltinType, CallableResultSource, IntrinsicTypeConstructor, ParameterMode, UnitCallTarget,
        UnitTypeKind,
    },
};

type Proof = ClosedRangeJoinContinuingMove<UnitExpressionId, UnitSymbolId>;

#[derive(Clone)]
pub(in super::super) struct IndependentRangeArm {
    control: ExpressionId,
    named: UnitSymbolId,
    backing: UnitSymbolId,
    movement: Proof,
    move_span: Span,
    pub(in super::super) proven: bool,
}

impl IndependentRangeArm {
    pub(in super::super) fn control(&self) -> ExpressionId {
        self.control
    }

    pub(super) fn call(&self) -> UnitExpressionId {
        self.movement.movement.call
    }

    pub(super) fn owner(&self) -> UnitSymbolId {
        self.movement.movement.root
    }

    pub(super) fn proof(self) -> Option<Proof> {
        self.proven.then_some(self.movement)
    }

    pub(super) fn available(&self, state: &State) -> bool {
        let owner = self.movement.movement.root;
        !state.moved.contains_key(&owner)
            && !state.non_owning.contains_key(&owner)
            && !state.borrow_bindings.contains_key(&owner)
    }

    pub(in super::super) fn loan<'a>(&self, state: &'a State) -> Option<&'a ActiveLoan> {
        if state.moved.contains_key(&self.backing)
            || !state
                .borrow_bindings
                .get(&self.named)
                .is_some_and(|place| place.is_root() && place.root() == self.backing)
        {
            return None;
        }
        let mut loans = state
            .loans
            .iter()
            .filter(|loan| loan.owner == ActiveLoanOwner::BorrowBinding(self.named));
        let source = loans.next()?;
        (loans.next().is_none()
            && source.kind == LoanKind::Shared
            && !source.reserved
            && matches!(&source.target, ActiveLoanTarget::Place(place)
                if place.is_root() && place.root() == self.backing))
        .then_some(source)
    }

    pub(in super::super) fn verifies(
        &self,
        index: usize,
        entry: &ActiveLoan,
        flows: &Flows,
        deliveries: &[UnitValueDeliveryFact],
    ) -> bool {
        let Some(state) = flows.next.as_ref() else {
            return false;
        };
        if flows.breaks.is_some() || flows.continues.is_some() || self.loan(state) != Some(entry) {
            return false;
        }
        let movement = self.movement.movement;
        let mut moves = deliveries
            .iter()
            .filter(|d| d.kind() == UnitValueDeliveryKind::Move);
        match index {
            0 => {
                state.moved.get(&movement.root) == Some(&self.move_span)
                    && moves.next().is_some_and(|d| {
                        d.call() == movement.call
                            && d.argument() == movement.operand
                            && d.place()
                                .is_some_and(|p| p.is_root() && p.root() == movement.root)
                    })
                    && moves.next().is_none()
            }
            1 => self.available(state) && moves.next().is_none(),
            _ => false,
        }
    }
}

impl Checker<'_> {
    pub(super) fn check_range_join_element(
        &mut self,
        element: StatementId,
        state: State,
        is_control: bool,
        (independent, replacement): (&Option<IndependentRangeArm>, &Option<RangeJoinArm>),
        (independent_proven, replacement_proven): (&mut Option<Proof>, &mut bool),
    ) -> Result<Flows, OwnershipCheckingError> {
        if !is_control {
            return self.check_statement(element, state);
        }
        if let Some(arm) = independent
            .as_ref()
            .filter(|arm| arm.available(&state) && self.formed_owned_locals.contains(&arm.owner()))
        {
            let prior = self.independent_range_arm.replace(arm.clone());
            let checked = self.check_statement(element, state);
            *independent_proven = self
                .independent_range_arm
                .take()
                .and_then(IndependentRangeArm::proof);
            self.independent_range_arm = prior;
            checked
        } else if let Some(arm) = replacement {
            let prior = self.range_join_arm.replace(arm.clone());
            let checked = self.check_statement(element, state);
            *replacement_proven = self.range_join_arm.take().is_some_and(|arm| arm.proven);
            self.range_join_arm = prior;
            checked
        } else {
            self.check_statement(element, state)
        }
    }

    pub(super) fn range_join_independent(
        &self,
        control: ExpressionId,
        named: UnitSymbolId,
        backing: UnitSymbolId,
    ) -> Option<IndependentRangeArm> {
        let ast = self.parsed.ast();
        let Expression::If {
            then_branch,
            else_branch: Some(_),
            ..
        } = ast.expressions().get(control).ok()?.payload()
        else {
            return None;
        };
        let Statement::ControlBody { elements } =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [only] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = ast.statements().get(*only).ok()?.payload()
        else {
            return None;
        };
        let call = self.unit_expression(*expression);
        let descriptor = self.typed.call(call)?;
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let [parameter] = descriptor.arguments() else {
            return None;
        };
        let operand = ast.expressions().get(argument.value).ok()?;
        let move_span = operand.span();
        let root = self.reference_symbol(move_span)?;
        let UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::List,
            arguments: types,
        } = self.typed.types().get(parameter.parameter_type())?
        else {
            return None;
        };
        let [element] = types.as_slice() else {
            return None;
        };
        if !type_arguments.is_empty()
            || descriptor.aborts()
            || descriptor.receiver().is_some()
            || descriptor.result_source() != CallableResultSource::Owned
            || !matches!(descriptor.target(), UnitCallTarget::Declaration(_))
            || self.typed.types().get(descriptor.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || parameter.mode() != ParameterMode::Value
            || parameter.crosses_thread()
            || parameter.parameter_index() != 0
            || parameter.argument_index() != 0
            || self.typed.types().get(*element) != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || argument.mode_marker.is_some()
            || argument.named_prefix.is_some()
            || !matches!(operand.payload(), Expression::Name)
            || root == backing
            || root == named
            || root.source_unit() != self.source_unit
            || !self.is_move_only_variable(root)
        {
            return None;
        }
        Some(IndependentRangeArm {
            control,
            named,
            backing,
            movement: Proof {
                movement: ClosedRangeJoinTerminalMove {
                    call,
                    operand: self.unit_expression(argument.value),
                    root,
                },
                birth: self.symbol_span(root).ok()?,
            },
            move_span,
            proven: false,
        })
    }
}
