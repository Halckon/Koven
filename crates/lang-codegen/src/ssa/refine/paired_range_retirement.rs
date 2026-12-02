//! Only a complete, immutable two-edge receipt admits a paired short Range.
use super::RefineInputs;
use lang_frontend::{
    ownership_checking::{BorrowSourceLoan, PairedRangeRetirement, RangeUseSite, UnitDropPoint},
    parser::{CallArgument, Expression, Statement},
    type_checking::{
        BuiltinType, IntrinsicTypeConstructor, ParameterMode, UnitExpressionId, UnitTypeKind,
    },
};
use std::collections::BTreeSet;

impl RefineInputs<'_> {
    pub(in crate::ssa) fn paired_range_proof(
        &self,
        outer: UnitExpressionId,
        arguments: &[CallArgument],
    ) -> Option<&PairedRangeRetirement> {
        if outer.source_unit() != self.source_unit {
            return None;
        }
        let proof = self.owned.paired_range_retirement(outer)?;
        let [left, right, last] = arguments else {
            return None;
        };
        let prefix = [left, right].map(|arg| UnitExpressionId::new(self.source_unit, arg.value));
        if prefix != proof.children().each_ref().map(|child| child.argument())
            || UnitExpressionId::new(self.source_unit, last.value) != proof.control()
        {
            return None;
        }
        let call = self.typed.call(outer)?;
        let [first, second, scalar] = call.arguments() else {
            return None;
        };
        if scalar.argument_index() != 2
            || scalar.parameter_index() != 2
            || scalar.mode() != ParameterMode::Value
            || scalar.crosses_thread()
            || self.typed.types().get(scalar.parameter_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || self.typed.expression_type(proof.control()) != Some(scalar.parameter_type())
            || if proof.is_mixed() {
                !self.mixed_parameter_prefix([first, second], prefix)
            } else {
                !self.exact_inline_range_parameter_prefix(call.arguments(), &arguments[..2])
            }
        {
            return None;
        }
        if proof.is_mixed() {
            let left = self.synchronous_borrow_use(outer, prefix[0])?;
            if left.origin() != proof.children()[0].target()
                || left.expression() != prefix[0]
                || left.end_point() != UnitDropPoint::CallReturn(outer)
                || left.source_loan().call() != prefix[0]
                || left.source_loan().argument().source_unit() != self.source_unit
            {
                return None;
            }
        }
        let first_range = usize::from(proof.is_mixed());
        for child in &proof.children()[first_range..] {
            let fact = self.unique_inline_range_use(child.argument())?;
            let source = fact.source_loan();
            let upstream = fact.upstream_source_loan()?;
            if child.call() != outer
                || child.target() != fact.origin()
                || fact.site() != RangeUseSite::Call(outer)
                || source.call() != child.argument()
                || source.argument() != upstream.call()
                || upstream.call().source_unit() != self.source_unit
                || upstream.argument().source_unit() != self.source_unit
            {
                return None;
            }
        }
        let ast = self.parsed.ast();
        let Expression::If {
            then_branch,
            else_branch: Some(_),
            ..
        } = ast.expressions().get(last.value).ok()?.payload()
        else {
            return None;
        };
        let Statement::ControlBody { elements } =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = ast.statements().get(*statement).ok()?.payload()
        else {
            return None;
        };
        (UnitExpressionId::new(self.source_unit, *expression) == proof.exit()
            && matches!(
                ast.expressions().get(*expression).ok()?.payload(),
                Expression::Return { value: None, .. }
            ))
        .then_some(proof)
    }

    pub(super) fn accepts_paired_range_retirement(
        &self,
        outer: UnitExpressionId,
        carrier: UnitExpressionId,
        args: &[CallArgument],
    ) -> bool {
        if self
            .selected_same_backing_range(outer, carrier, args, None)
            .is_some()
        {
            return true;
        }
        self.paired_range_proof(outer, args).is_some_and(|proof| {
            proof.children()[usize::from(proof.is_mixed())..]
                .iter()
                .any(|child| child.argument() == carrier)
        })
    }

    pub(in crate::ssa) fn paired_range_source_controls(
        &self,
        carrier: UnitExpressionId,
        upstream: BorrowSourceLoan<UnitExpressionId>,
    ) -> Option<BTreeSet<usize>> {
        let fact = self.unique_inline_range_use(carrier)?;
        let RangeUseSite::Call(outer) = fact.site() else {
            return None;
        };
        if fact.upstream_source_loan() != Some(upstream) || outer.source_unit() != self.source_unit
        {
            return None;
        }
        let ast = self.parsed.ast();
        let Expression::Call { arguments, .. } =
            ast.expressions().get(outer.expression()).ok()?.payload()
        else {
            return None;
        };
        if let Some(controls) =
            self.selected_same_backing_range(outer, carrier, arguments, Some(upstream))
        {
            return Some(controls);
        }
        let proof = self.paired_range_proof(outer, arguments)?;
        proof
            .children()
            .iter()
            .any(|child| child.argument() == carrier)
            .then(|| {
                BTreeSet::from([
                    proof.control().expression().index(),
                    proof.exit().expression().index(),
                ])
            })
    }
}

impl RefineInputs<'_> {
    fn mixed_parameter_prefix(
        &self,
        checked: [&lang_frontend::type_checking::UnitCallArgumentDescriptor; 2],
        prefix: [UnitExpressionId; 2],
    ) -> bool {
        checked.iter().zip([IntrinsicTypeConstructor::List, IntrinsicTypeConstructor::View])
                    .enumerate().all(|(i, (mapping, expected))| {
                        mapping.argument_index() == i && mapping.parameter_index() == i
                            && mapping.mode() == ParameterMode::Borrow && !mapping.crosses_thread()
                            && self.typed.expression_type(prefix[i]) == Some(mapping.parameter_type())
                            && matches!(self.typed.types().get(mapping.parameter_type()),
                                Some(UnitTypeKind::Intrinsic{constructor, arguments})
                                    if *constructor == expected && matches!(arguments.as_slice(), [element]
                                        if self.typed.types().get(*element) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))))
                    })
    }

    // Same exact actual call-site and AST mappings as the planned Refine
    // transaction. The ordinary paired proof (distinct roots) stays unchanged.
    pub(in crate::ssa) fn selected_same_backing_range(
        &self,
        outer: UnitExpressionId,
        carrier: UnitExpressionId,
        arguments: &[CallArgument],
        expected: Option<BorrowSourceLoan<UnitExpressionId>>,
    ) -> Option<BTreeSet<usize>> {
        use lang_frontend::ownership_checking::{LoanKind, UnitDropTarget, UnitLoanTarget};
        let proof =
            self.owned
                .same_backing_range(lang_frontend::type_checking::UnitItemId::new(
                    self.source_unit,
                    self.function_item?,
                ))?;
        if outer != proof.consumer()
            || outer.source_unit() != self.source_unit
            || carrier.source_unit() != self.source_unit
        {
            return None;
        }
        self.source_plan.call_site(self.source_token, outer)?;
        let [left, right, scalar] = arguments else {
            return None;
        };
        let prefix =
            [left, right].map(|operand| UnitExpressionId::new(self.source_unit, operand.value));
        let checked = self.typed.call(outer)?;
        let [first, second, third] = checked.arguments() else {
            return None;
        };
        let mixed = proof.mixed_chains();
        let prefix_matches = if mixed.is_some() {
            self.mixed_parameter_prefix([first, second], prefix)
        } else {
            self.exact_inline_range_parameter_prefix(checked.arguments(), &arguments[..2])
        };
        if !prefix_matches
            || third.argument_index() != 2
            || third.parameter_index() != 2
            || third.mode() != ParameterMode::Value
            || third.crosses_thread()
            || self.typed.types().get(third.parameter_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || self.typed.expression_type(proof.control()) != Some(third.parameter_type())
            || proof.control() != UnitExpressionId::new(self.source_unit, scalar.value)
            || proof.normal_point() != UnitDropPoint::CallReturn(outer)
        {
            return None;
        }
        let UnitDropPoint::ControlTransfer(exit) = proof.early_point() else {
            return None;
        };
        if exit.source_unit() != self.source_unit
            || proof.owner_drop().point() != proof.early_point()
        {
            return None;
        }
        let owner = match proof.owner_drop().target() {
            UnitDropTarget::Named(root) => root,
            _ => return None,
        };
        let authorize_range = |operand,
                               chain: &[lang_frontend::ownership_checking::UnitLoanFact; 3]|
         -> Option<bool> {
            let [upstream, source, child] = chain;
            let fact = self.unique_inline_range_use(operand)?;
            let actual_upstream = fact.upstream_source_loan()?;
            let actual_source = fact.source_loan();
            if fact.site() != RangeUseSite::Call(outer)
                || !matches!(fact.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == owner)
                || child.call() != outer
                || child.argument() != operand
                || source.call() != operand
                || actual_source.call() != source.call()
                || actual_source.argument() != source.argument()
                || actual_upstream.call() != upstream.call()
                || actual_upstream.argument() != upstream.argument()
                || chain
                    .iter()
                    .any(|loan| loan.kind() != LoanKind::Shared || loan.target() != fact.origin())
            {
                return None;
            }
            Some(operand == carrier && expected.is_none_or(|source| source == actual_upstream))
        };
        let authorized = if let Some(([list_source, list_child], range)) = mixed {
            use lang_frontend::ownership_checking::{
                UnitValueDeliveryKind, UnitValueDeliverySource,
            };
            let delivery = proof.mixed_owner_delivery()?;
            if delivery.kind() != UnitValueDeliveryKind::Move
                || delivery.argument() != proof.owner_move()
                || delivery.call().source_unit() != self.source_unit
                || !matches!(delivery.source(), UnitValueDeliverySource::Place(place)
                    if place.is_root() && place.root() == owner)
            {
                return None;
            }
            let operand = prefix[0];
            let list = self.synchronous_borrow_use(outer, operand)?;
            if !matches!(list.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == owner)
                || list.expression() != operand
                || list.end_point() != UnitDropPoint::CallReturn(outer)
                || list_child.call() != outer
                || list_child.argument() != operand
                || list_source.call() != operand
                || [list_source, list_child]
                    .iter()
                    .any(|loan| loan.kind() != LoanKind::Shared || loan.target() != list.origin())
                || list.source_loan().call() != list_source.call()
                || list.source_loan().argument() != list_source.argument()
            {
                return None;
            }
            authorize_range(prefix[1], range)?
        } else {
            let [left, right] = proof.chains()?;
            authorize_range(prefix[0], left)? | authorize_range(prefix[1], right)?
        };

        let mut controls = BTreeSet::from([
            proof.control().expression().index(),
            exit.expression().index(),
        ]);
        if let Some(guard) = proof.guard() {
            let node = self
                .parsed
                .ast()
                .expressions()
                .get(proof.control().expression())
                .ok()?;
            let Expression::If { condition, .. } = node.payload() else {
                return None;
            };
            if guard != UnitExpressionId::new(self.source_unit, *condition)
                || !controls.insert(guard.expression().index())
            {
                return None;
            }
        }
        authorized.then_some(controls)
    }
}
