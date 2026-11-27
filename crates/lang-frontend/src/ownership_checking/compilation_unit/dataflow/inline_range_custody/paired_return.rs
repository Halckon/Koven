use super::*;
use crate::parser::{CallArgument, Statement};

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn paired_range_return_site(
        &self,
        consumer: ExpressionId,
    ) -> Option<([&CallArgument; 2], UnitExpressionId, UnitExpressionId)> {
        let ast = self.parsed.ast();
        let expression = |id| ast.expressions().get(id).ok().map(|row| row.payload());
        let Expression::Call { arguments, .. } = expression(consumer)? else {
            return None;
        };
        let [first, second, control] = arguments.as_slice() else {
            return None;
        };
        if arguments
            .iter()
            .any(|arg| arg.mode_marker.is_some() || arg.named_prefix.is_some())
        {
            return None;
        }
        let typed = self.typed.call(self.unit_expression(consumer))?;
        if typed.aborts()
            || typed.receiver().is_some()
            || !matches!(typed.target(), UnitCallTarget::Declaration(_))
            || typed.result_source() != CallableResultSource::Owned
            || self.typed.types().get(typed.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || typed.arguments().len() != 3
            || !typed
                .arguments()
                .iter()
                .zip([
                    ParameterMode::Borrow,
                    ParameterMode::Borrow,
                    ParameterMode::Value,
                ])
                .enumerate()
                .all(|(slot, (actual, mode))| {
                    actual.argument_index() == slot
                        && actual.parameter_index() == slot
                        && actual.mode() == mode
                        && !actual.crosses_thread()
                })
        {
            return None;
        }
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = expression(control.value)?
        else {
            return None;
        };
        if !matches!(expression(*condition)?, Expression::Name)
            || self
                .typed
                .expression_type(self.unit_expression(*condition))
                .and_then(|ty| self.typed.types().get(ty))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        {
            return None;
        }
        let Statement::ControlBody { elements } =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression {
            expression: transfer,
        } = ast.statements().get(*statement).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            expression(*transfer)?,
            Expression::Return { value: None, .. }
        ) {
            return None;
        }
        let Statement::Expression {
            expression: literal,
        } = ast.statements().get(*other).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            expression(*literal)?,
            Expression::Literal(LiteralKind::Integer(_))
        ) || self
            .typed
            .expression_type(self.unit_expression(*literal))
            .and_then(|ty| self.typed.types().get(ty))
            != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        {
            return None;
        }
        Some((
            [first, second],
            self.unit_expression(control.value),
            self.unit_expression(*transfer),
        ))
    }
}

impl Checker<'_> {
    /// Require an exact one-to-one publication. A completed planner edge never
    /// promotes a duplicate or partially delivered checker RangeUse.
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn mismatched_paired_range_retirement(
        &self,
        proofs: &[crate::ownership_checking::PairedRangeRetirement],
    ) -> Option<UnitExpressionId> {
        use crate::ownership_checking::{PairedRangeRetirement, RangeUseSite};
        use std::collections::BTreeMap;
        let mut mixed = BTreeMap::new();
        for proof in proofs.iter().filter(|proof| proof.is_mixed()) {
            let Some(Some(site)) = self.mixed_range_returns.get(&proof.outer()) else {
                return Some(proof.outer());
            };
            if mixed.insert(proof.outer(), proof).is_some()
                || site.outer.source_unit() != self.source_unit
                || proof.control() != site.control
                || proof.exit() != site.exit
                || proof.children().each_ref().map(|child| child.argument())
                    != [site.left, site.carrier]
            {
                return Some(proof.outer());
            }
        }
        if let Some((&outer, _)) = self
            .mixed_range_returns
            .iter()
            .find(|(outer, _)| !mixed.contains_key(outer))
        {
            return Some(outer);
        }
        let mut sites = BTreeMap::<_, [Option<&_>; 2]>::new();
        for fact in &self.borrow_results.range_uses {
            let RangeUseSite::Call(outer) = fact.site() else {
                continue;
            };
            if outer.source_unit() != self.source_unit {
                continue;
            }
            if mixed.contains_key(&outer) {
                continue;
            }
            let Some((prefix, _, _)) = self.paired_range_return_site(outer.expression()) else {
                continue;
            };
            let Some(member) = prefix
                .iter()
                .position(|arg| self.unit_expression(arg.value) == fact.expression())
            else {
                return Some(outer);
            };
            let pair = sites.entry(outer).or_default();
            if pair[member].replace(fact).is_some() {
                return Some(outer);
            }
        }

        let mut proven = BTreeMap::<_, &PairedRangeRetirement>::new();
        for proof in proofs.iter().filter(|proof| !proof.is_mixed()) {
            if !sites.contains_key(&proof.outer()) || proven.insert(proof.outer(), proof).is_some()
            {
                return Some(proof.outer());
            }
        }
        for (outer, members) in sites {
            let Some(proof) = proven.get(&outer) else {
                return Some(outer);
            };
            let Some((_, control, exit)) = self.paired_range_return_site(outer.expression()) else {
                return Some(outer);
            };
            if proof.control() != control || proof.exit() != exit {
                return Some(outer);
            }
            for (fact, child) in members.into_iter().zip(proof.children()) {
                let Some(fact) = fact else { return Some(outer) };
                let source = fact.source_loan();
                let Some(upstream) = fact.upstream_source_loan() else {
                    return Some(outer);
                };
                if child.call() != outer
                    || child.argument() != fact.expression()
                    || child.target() != fact.origin()
                    || source.call() != fact.expression()
                    || source.argument() != upstream.call()
                    || upstream.call().source_unit() != self.source_unit
                    || upstream.argument().source_unit() != self.source_unit
                {
                    return Some(outer);
                }
            }
        }
        None
    }
}
