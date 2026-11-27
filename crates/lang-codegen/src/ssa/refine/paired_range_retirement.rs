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
                ![first, second].iter().zip([IntrinsicTypeConstructor::List, IntrinsicTypeConstructor::View])
                    .enumerate().all(|(i, (mapping, expected))| {
                        mapping.argument_index() == i && mapping.parameter_index() == i
                            && mapping.mode() == ParameterMode::Borrow && !mapping.crosses_thread()
                            && self.typed.expression_type(prefix[i]) == Some(mapping.parameter_type())
                            && matches!(self.typed.types().get(mapping.parameter_type()),
                                Some(UnitTypeKind::Intrinsic{constructor, arguments})
                                    if *constructor == expected && matches!(arguments.as_slice(), [element]
                                        if self.typed.types().get(*element) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))))
                    })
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
