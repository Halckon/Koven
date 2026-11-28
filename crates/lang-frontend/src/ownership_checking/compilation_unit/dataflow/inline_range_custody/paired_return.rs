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
        let mut selected_mixed = None;
        if let Some(site) = self.mixed_single_backing_site.as_ref() {
            let authenticate = || {
                let scope = self.same_backing_range.as_ref()?;
                let mut left = self
                    .borrow_results
                    .call_uses
                    .iter()
                    .filter(|fact| fact.call() == site.outer && fact.argument() == site.left);
                let list_use = left.next()?;
                let mut right = self
                    .borrow_results
                    .range_uses
                    .iter()
                    .filter(|fact| fact.site() == RangeUseSite::Call(site.outer));
                let range_use = right.next()?;
                if left.next().is_some() || right.next().is_some() {
                    return None;
                }
                scope
                    .matches_seal(site.outer, |receipt| {
                        let Some(([ls, lc], [ru, rs, rc])) = receipt.mixed_chains() else {
                            return false;
                        };
                        let key = |loan: &crate::ownership_checking::UnitLoanFact| {
                            (loan.call(), loan.argument())
                        };
                        receipt.control() == site.control
                            && receipt.early_point()
                                == crate::ownership_checking::UnitDropPoint::ControlTransfer(
                                    site.exit,
                                )
                            && lc.call() == site.outer
                            && lc.argument() == site.left
                            && rc.call() == site.outer
                            && rc.argument() == site.carrier
                            && list_use.origin() == ls.target()
                            && range_use.origin() == rs.target()
                            && list_use.expression() == site.left
                            && range_use.expression() == site.carrier
                            && (
                                list_use.source_loan().call(),
                                list_use.source_loan().argument(),
                            ) == key(ls)
                            && (
                                range_use.source_loan().call(),
                                range_use.source_loan().argument(),
                            ) == key(rs)
                            && range_use
                                .upstream_source_loan()
                                .is_some_and(|loan| (loan.call(), loan.argument()) == key(ru))
                    })
                    .then_some(())
            };
            if authenticate().is_none() {
                return Some(site.outer);
            }
            selected_mixed = Some(site.outer);
        }
        let mut sites = BTreeMap::<_, [Option<&_>; 2]>::new();
        for fact in &self.borrow_results.range_uses {
            let RangeUseSite::Call(outer) = fact.site() else {
                continue;
            };
            if outer.source_unit() != self.source_unit {
                continue;
            }
            if mixed.contains_key(&outer) || selected_mixed == Some(outer) {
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
            let Some((_, control, exit)) = self.paired_range_return_site(outer.expression()) else {
                return Some(outer);
            };
            if !proven.contains_key(&outer)
                && let Some(scope) = &self.same_backing_range
                && scope.matches_seal(outer, |receipt| {
                    receipt.early.control == control
                        && receipt.early.point
                            == crate::ownership_checking::UnitDropPoint::ControlTransfer(exit)
                        && receipt.chains().is_some_and(|chains| {
                            members.into_iter().zip(chains).all(|(row, chain)| {
                                let Some(row) = row else { return false };
                                let [upstream, source, child] = chain;
                                row.expression() == child.argument()
                                    && child.call() == outer
                                    && child.target() == row.origin()
                                    && source.target() == row.origin()
                                    && row.source_loan().call() == source.call()
                                    && row.source_loan().argument() == source.argument()
                                    && row.upstream_source_loan().is_some_and(|loan| {
                                        loan.call() == upstream.call()
                                            && loan.argument() == upstream.argument()
                                    })
                            })
                        })
                })
            {
                continue;
            }
            let Some(proof) = proven.get(&outer) else {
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

impl Checker<'_> {
    /// One lexical pass per source, after local kinds are known. Possible
    /// collisions do not authorize a competing site; ordinary shapes remain
    /// on their old route. Runtime checking still needs the formed root/count.
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn same_backing_candidate(
        &self,
    ) -> Option<super::super::drop_planner::SameBackingScope> {
        use crate::{
            parser::{FunctionBody, FunctionForm, Item},
            type_checking::UnitItemId,
        };
        let ast = self.parsed.ast();
        let expression = |statement| match ast.statements().get(statement).ok()?.payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let candidates = self.parsed.roots().iter().filter_map(|&item| {
            let Item::Function {
                extension_receiver: None, type_parameters, parameters,
                form: FunctionForm::Explicit { body: FunctionBody::Block(body), .. }, ..
            } = ast.items().get(item).ok()?.payload() else { return None };
            if !type_parameters.is_empty() || parameters.len() != 1 { return None; }
            let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload()
            else { return None; };
            let [formed, count, pair, tail] = elements.as_slice() else { return None };
            if ![formed, count].iter().all(|id| matches!(ast.statements().get(**id).ok().map(|node| node.payload()),
                Some(Statement::LocalVariable { .. }))) { return None; }
            let outer = expression(*pair)?;
            let ([first, second], _, _) = self.paired_range_return_site(outer)?;
            let backing = |carrier| {
                // At lexical selection time the count declaration has not
                // executed. Match the checked carrier origin only; the real
                // inline Range admission still requires the formed count.
                let producer = self.borrowed_call_source(carrier)?;
                let argument = self.borrowed_call_source(producer)?;
                let place = self.place(argument).ok()??;
                place.is_root().then_some((place.root(), producer))
            };
            let (right, rhs) = backing(second.value)?;
            let list = self.typed.symbol_type(right)?;
            let (root, lhs, mixed) = if self.complementary_range_count(first.value, second.value).is_some() {
                let (root, lhs) = backing(first.value)?;
                (root, lhs, false)
            } else {
                let carrier = self.typed.call(self.unit_expression(second.value))?;
                let UnitCallTarget::Declaration(provider) = carrier.target() else { return None; };
                let provider = self.names.index().declarations().get(provider.index())?;
                if provider.name() != "take" || !self.range_call_is_proven(carrier) {
                    return None;
                }
                let Expression::Call { arguments, .. } = ast.expressions().get(second.value).ok()?.payload() else { return None; };
                let [_, count] = arguments.as_slice() else { return None; };
                let count = ast.expressions().get(count.value).ok()?;
                if !matches!(count.payload(), Expression::Name)
                    || self.variable_kinds.get(&self.reference_symbol(count.span())?) != Some(&crate::parser::VariableKind::Val)
                {
                    return None;
                }
                let root = self.qualified_list_return_root(first.value, list)?;
                if self.variable_kinds.get(&root) != Some(&crate::parser::VariableKind::Val) {
                    return None;
                }
                let left = self.typed.call(self.unit_expression(first.value))?;
                let upstream = self.typed.call(self.unit_expression(rhs))?;
                if left.target() != upstream.target() || first.value == rhs {
                    return None;
                }
                (root, first.value, true)
            };
            if root != right || lhs == rhs { return None; }
            if !matches!(self.typed.types().get(list),
                Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::List, arguments })
                if matches!(arguments.as_slice(), [inner]
                    if self.typed.types().get(*inner)==Some(&UnitTypeKind::Builtin(BuiltinType::Int))))
            { return None; }
            let tail = expression(*tail)?;
            let Expression::Call { arguments, .. } = ast.expressions().get(tail).ok()?.payload()
            else { return None; };
            let [argument] = arguments.as_slice() else { return None };
            let checked = self.typed.call(self.unit_expression(tail))?;
            let [mapping] = checked.arguments() else { return None };
            let place = self.place(argument.value).ok()??;
            if !matches!(checked.target(), UnitCallTarget::Declaration(_))
                || checked.aborts() || checked.receiver().is_some()
                || !checked.instance().type_arguments().is_empty()
                || checked.result_source() != CallableResultSource::Owned
                || self.typed.types().get(checked.return_type()) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                || mapping.mode() != ParameterMode::Value || mapping.crosses_thread()
                || mapping.argument_index()!=0 || mapping.parameter_index()!=0 || mapping.parameter_type()!=list
                || argument.mode_marker.is_some() || argument.named_prefix.is_some()
                || !matches!(ast.expressions().get(argument.value).ok()?.payload(), Expression::Name)
                || !place.is_root() || place.root()!=root
            { return None; }
            let scope = super::super::drop_planner::SameBackingScope::new(
                self.unit_expression(outer), self.unit_expression(argument.value), UnitItemId::new(self.source_unit,item), mixed);
            scope.bind_owner(root).then_some(scope)
        });
        let mut homogeneous = None;
        let mut mixed = None;
        let mut homogeneous_collision = false;
        let mut mixed_collision = false;
        for candidate in candidates {
            let (slot, collision) = if candidate.mixed() {
                (&mut mixed, &mut mixed_collision)
            } else {
                (&mut homogeneous, &mut homogeneous_collision)
            };
            *collision |= slot.replace(candidate).is_some();
        }
        // Never replace an independently qualifying original Range pair with
        // a heterogeneous lexical candidate that may not reach formation.
        if homogeneous_collision {
            return None;
        }
        homogeneous.or_else(|| if mixed_collision { None } else { mixed })
    }
}
