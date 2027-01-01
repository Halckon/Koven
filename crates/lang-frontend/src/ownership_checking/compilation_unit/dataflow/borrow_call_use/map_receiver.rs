//! MBC01: a direct Shared member receiver may continue exactly one named inout Map slot loan.
//! The caller's exclusive formal is never moved or ended; all other result continuations fail closed.
use super::super::{
    ActiveLoanTarget, State, UnitCallReceiverOwnershipContract, UnitReceiverOwnershipFact,
    UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
};
use super::{
    ActiveLoanOwner, BorrowCallUseFact, BorrowSourceLoan, Checker, DropPoint, ExpressionId,
    LoanKind, LoanTarget, StagedBorrowCallUse,
};
use crate::{
    name_resolution::SymbolKind,
    ownership_checking::{OwnershipBindingKind, UnitCallArgumentOwnershipKind, UnitOwnershipPlace},
    parser::{CallArgument, Expression},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, IntrinsicTypeConstructor, ParameterMode,
        UnitCallReceiverOrigin, UnitCallTarget, UnitMapRequireValueDescriptor, UnitTypeKind,
    },
};

pub(in crate::ownership_checking::compilation_unit::dataflow) struct MapMemberReceiver {
    map: UnitMapRequireValueDescriptor,
    place: UnitOwnershipPlace,
    contract: UnitCallReceiverOwnershipContract,
}

pub(in crate::ownership_checking::compilation_unit::dataflow) struct StagedMapMemberReceiver {
    usage: StagedBorrowCallUse,
    receiver: UnitReceiverOwnershipFact,
}

impl StagedMapMemberReceiver {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn publish(
        self,
        checker: &mut Checker<'_>,
    ) {
        self.usage.publish(checker);
        checker.receiver_facts.push(self.receiver);
    }
}

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn map_member_receiver_candidate(
        &self,
        call: ExpressionId,
        receiver: ExpressionId,
        contract: UnitCallReceiverOwnershipContract,
        args: &[CallArgument],
    ) -> Option<MapMemberReceiver> {
        let outer = self.unit_expression(call);
        let inner = self.unit_expression(receiver);
        let propagation = self.map_receiver_propagation?;
        let propagated = self.typed.result_propagation(propagation)?;
        let unit = self.typed.types().builtin(BuiltinType::Unit)?;
        let outer_desc = self.typed.call(outer)?;
        let receiver_desc = outer_desc.receiver()?;
        if propagation.source_unit() != self.source_unit
            || propagated.operand() != outer
            || propagated.success_type() != unit
            || propagated.operand_carrier() != outer_desc.return_type()
        {
            return None;
        }
        let map = (*self.map_receiver_requires.get(&inner)?)?;
        if outer_desc.aborts()
            || outer_desc.result_source() != CallableResultSource::Owned
            || !matches!(outer_desc.target(), UnitCallTarget::Symbol(_))
            || receiver_desc.mode() != ParameterMode::Borrow
            || receiver_desc.origin() != UnitCallReceiverOrigin::Expression(inner)
            || receiver_desc.ty() != map.value_type()
            || contract.call() != outer
            || contract.target() != outer_desc.target()
            || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
            || contract.source() != UnitCallReceiverOrigin::Expression(inner)
            || contract.receiver_type() != map.value_type()
            || map.receiver().source_unit() != self.source_unit
            || map.key().source_unit() != self.source_unit
            || self.typed.expression_falls_through(inner) != Some(true)
            || self.typed.expression_falls_through(outer) != Some(true)
        {
            return None;
        }
        let expressions = self.parsed.ast().expressions();
        let inner_node = expressions.get(receiver).ok()?;
        let outer_node = expressions.get(call).ok()?;
        let Expression::Call {
            callee,
            arguments: inner_args,
            ..
        } = inner_node.payload()
        else {
            return None;
        };
        let Expression::Member {
            receiver: map_source,
            safe: false,
            ..
        } = expressions.get(*callee).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call { callee, .. } = outer_node.payload() else {
            return None;
        };
        let Expression::Member {
            receiver: member_receiver,
            safe: false,
            ..
        } = expressions.get(*callee).ok()?.payload()
        else {
            return None;
        };
        if *map_source != map.receiver().expression()
            || *member_receiver != receiver
            || inner_args.len() != 1
            || inner_args[0].value != map.key().expression()
            || inner_args[0].named_prefix.is_some()
            || inner_args[0].mode_marker.is_some()
            || self.typed.expression_type(inner) != Some(map.value_type())
            || self.typed.expression_type(map.key()) != Some(map.key_type())
        {
            return None;
        }
        let receiver_node = expressions.get(map.receiver().expression()).ok()?;
        if !matches!(receiver_node.payload(), Expression::Name) {
            return None;
        }
        let place = self.place(map.receiver().expression()).ok()??;
        let root = place.root();
        if !place.is_root()
            || root.source_unit() != self.source_unit
            || self.symbol_kind(root) != Some(SymbolKind::ValueParameter)
            || self.bindings.get(&root)?.kind() != OwnershipBindingKind::Exclusive
        {
            return None;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.typed.types().get(map.value_type())?
        else {
            return None;
        };
        if !arguments.is_empty()
            || self.typed.copyability(map.value_type()) != Copyability::MoveOnly
            || !self
                .typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| {
                    matches!(
                        nominal.kind(),
                        crate::type_checking::NominalKind::Class
                            | crate::type_checking::NominalKind::ValueClass
                    )
                })
        {
            return None;
        }
        let map_ty = self.typed.expression_type(map.receiver())?;
        if !matches!(self.typed.types().get(map_ty), Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::MutableMap, arguments }) if arguments.as_slice() == [map.key_type(), map.value_type()])
        {
            return None;
        }
        let independent_name = |expression| {
            let node = expressions.get(expression).ok()?;
            if !matches!(node.payload(), Expression::Name) {
                return None;
            }
            let named = self.place(expression).ok()??;
            (named.is_root() && named.root() != root).then_some(named.root())
        };
        independent_name(map.key().expression())?;
        let mapped = outer_desc.arguments();
        if args.len() != mapped.len()
            || !args.iter().enumerate().all(|(index, arg)| {
                arg.named_prefix.is_none()
                    && arg.mode_marker.is_none()
                    && independent_name(arg.value).is_some()
                    && mapped.iter().any(|parameter| {
                        parameter.argument_index() == index
                            && !parameter.crosses_thread()
                            && self.typed.expression_type(self.unit_expression(arg.value))
                                == Some(parameter.parameter_type())
                            && (parameter.mode() == ParameterMode::Borrow
                                || (parameter.mode() == ParameterMode::Value
                                    && self.typed.copyability(parameter.parameter_type())
                                        == Copyability::Copyable))
                    })
            })
        {
            return None;
        }
        Some(MapMemberReceiver {
            map,
            place,
            contract,
        })
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn stage_map_member_receiver(
        &mut self,
        candidate: MapMemberReceiver,
        first: usize,
        state: &mut State,
    ) -> Option<StagedMapMemberReceiver> {
        let MapMemberReceiver {
            map,
            place,
            contract,
        } = candidate;
        let inner = map.expression();
        let outer = contract.call();
        let origin = LoanTarget::Place(place.clone());
        if state.borrow_bindings.contains_key(&place.root())
            || state.immutable_captures.contains_key(&place.root())
        {
            return None;
        }
        let mut rows = self
            .loans
            .get(first..)?
            .iter()
            .filter(|row| row.call() == inner && row.argument() == map.receiver());
        let row = rows.next()?;
        if rows.next().is_some() || row.kind() != LoanKind::Shared || row.target() != &origin {
            return None;
        }
        if state.loans.iter().filter(|loan| matches!(&loan.target, ActiveLoanTarget::Place(active) if active.root() == place.root())).count() != 1 {
            return None;
        }
        let mut live = state.loans.iter_mut().filter(|loan| {
            loan.owner == ActiveLoanOwner::Call(inner) && loan.origin == row.begin_span()
        });
        let loan = live.next()?;
        if live.next().is_some()
            || loan.kind != LoanKind::Shared
            || loan.reserved
            || loan.target != ActiveLoanTarget::Place(place.clone())
        {
            return None;
        }
        loan.owner = ActiveLoanOwner::Call(outer);
        // The receiver borrows that exact retained Map root, not a temporary owner.
        let receiver = UnitReceiverOwnershipFact::new(
            outer,
            contract.source(),
            UnitReceiverOwnershipTarget::Place(place),
            UnitReceiverOwnershipKind::SharedLoan,
            contract.receiver_type(),
            contract.receiver_span(),
            contract.call_span(),
            contract.declaration_span(),
        );
        let usage = StagedBorrowCallUse {
            use_fact: BorrowCallUseFact {
                expression: inner,
                call: outer,
                argument: inner,
                source_loan: BorrowSourceLoan {
                    call: inner,
                    argument: map.receiver(),
                },
                origin,
                parent: None,
                end_point: DropPoint::CallReturn(outer),
            },
            early: None,
        };
        Some(StagedMapMemberReceiver { usage, receiver })
    }
}
