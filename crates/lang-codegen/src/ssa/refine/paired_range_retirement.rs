//! Only a complete, immutable two-edge receipt admits a paired short Range.
use super::RefineInputs;
use lang_frontend::{
    ownership_checking::{BorrowSourceLoan, PairedRangeRetirement, RangeUseSite},
    parser::{CallArgument, Expression, Statement},
    type_checking::{BuiltinType, ParameterMode, UnitExpressionId, UnitTypeKind},
};
use std::collections::BTreeSet;

impl RefineInputs<'_> {
    fn paired_range_proof(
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
        let [_, _, scalar] = call.arguments() else {
            return None;
        };
        if scalar.argument_index() != 2
            || scalar.parameter_index() != 2
            || scalar.mode() != ParameterMode::Value
            || scalar.crosses_thread()
            || self.typed.types().get(scalar.parameter_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || self.typed.expression_type(proof.control()) != Some(scalar.parameter_type())
            || !self.exact_inline_range_parameter_prefix(call.arguments(), &arguments[..2])
        {
            return None;
        }
        for child in proof.children() {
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
            proof
                .children()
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
