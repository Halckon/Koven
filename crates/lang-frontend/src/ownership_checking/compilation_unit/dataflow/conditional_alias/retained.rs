//! Narrow source matcher: immutable pair, read-only print before a two-argument
//! direct callback consumer, and two original root reads afterwards.
use super::*;
use crate::parser::StringPart;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct RetainedSite {
    pub(in crate::ownership_checking::compilation_unit) prelude: [StatementId; 4],
    pub(in crate::ownership_checking::compilation_unit) suffix: StatementId,
    pub(in crate::ownership_checking::compilation_unit) reads: [UnitExpressionId; 2],
    pub(in crate::ownership_checking::compilation_unit) scalar:
        (UnitExpressionId, Option<UnitSymbolId>),
    pub(in crate::ownership_checking::compilation_unit) first: Option<FirstSite>,
    pub(in crate::ownership_checking::compilation_unit) callback_slot: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct FirstSite {
    pub(in crate::ownership_checking::compilation_unit) statement: StatementId,
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) scalar: (UnitExpressionId, UnitSymbolId),
    pub(in crate::ownership_checking::compilation_unit) callback: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) callback_slot: usize,
    pub(in crate::ownership_checking::compilation_unit) following_print:
        (StatementId, UnitExpressionId),
}

impl Checker<'_> {
    pub(super) fn retained_alias_site(
        &self,
        scope: StatementId,
        elements: &[StatementId],
    ) -> Option<Site> {
        let (a, b, left, right, split_statement, between, preceding, call_statement, suffix) =
            match *elements {
                [a, b, left, right, split, between, call, suffix] => {
                    (a, b, left, right, split, between, None, call, suffix)
                }
                [
                    a,
                    b,
                    left,
                    right,
                    split,
                    between,
                    first,
                    middle,
                    last,
                    suffix,
                ] => (
                    a,
                    b,
                    left,
                    right,
                    split,
                    between,
                    Some((first, middle)),
                    last,
                    suffix,
                ),
                _ => return None,
            };
        let ast = self.parsed.ast();
        let payload = |id| ast.expressions().get(id).ok().map(|n| n.payload());
        let declaration = |id| {
            let Statement::LocalVariable { declaration } = ast.statements().get(id).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            Some((*self.marker_symbol(*name)?, *initializer))
        };
        let reference = |id| {
            let node = ast.expressions().get(id).ok()?;
            matches!(node.payload(), Expression::Name).then_some(())?;
            self.reference_symbol(node.span())
        };
        let statement_expression = |id| {
            let Statement::Expression { expression } = ast.statements().get(id).ok()?.payload()
            else {
                return None;
            };
            Some(*expression)
        };
        let (a_symbol, a_initializer) = declaration(a)?;
        let (b_symbol, b_initializer) = declaration(b)?;
        if a_symbol == b_symbol
            || !self.is_move_only_variable(a_symbol)
            || !self.is_move_only_variable(b_symbol)
        {
            return None;
        }
        self.construction_descriptors
            .get(&self.unit_expression(a_initializer))?;
        self.construction_descriptors
            .get(&self.unit_expression(b_initializer))?;
        let (left_symbol, left_formation) = declaration(left)?;
        let (right_symbol, right_formation) = declaration(right)?;
        let arms = [
            self.conditional_capture_identity(left_formation)?,
            self.conditional_capture_identity(right_formation)?,
        ];
        if arms[0].source != a_symbol
            || arms[1].source != b_symbol
            || left_symbol == right_symbol
            || !self.is_move_only_variable(left_symbol)
            || !self.is_move_only_variable(right_symbol)
        {
            return None;
        }
        let (chosen, split) = declaration(split_statement)?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = payload(split)?
        else {
            return None;
        };
        let arm_name = |id| {
            let node = ast.statements().get(id).ok()?;
            let node = if let Statement::ControlBody { elements } = node.payload() {
                let [only] = elements.as_slice() else {
                    return None;
                };
                ast.statements().get(*only).ok()?
            } else {
                node
            };
            let Statement::Expression { expression } = node.payload() else {
                return None;
            };
            reference(*expression)
        };
        if self.symbol_kind(reference(*condition)?) != Some(SymbolKind::ValueParameter)
            || arm_name(*then_branch)? != left_symbol
            || arm_name(*other)? != right_symbol
            || !self.is_move_only_variable(chosen)
            || [left_symbol, right_symbol]
                .iter()
                .any(|symbol| self.statement_live_after[split_statement.index()].contains(symbol))
            || self.statement_live_after[call_statement.index()].contains(&chosen)
            || !self.statement_live_after[between.index()].contains(&chosen)
            || ![a_symbol, b_symbol]
                .iter()
                .all(|root| self.statement_live_after[call_statement.index()].contains(root))
        {
            return None;
        }
        let parse_call = |statement| {
            let call = statement_expression(statement)?;
            let Expression::Call {
                callee, arguments, ..
            } = payload(call)?
            else {
                return None;
            };
            reference(*callee)?;
            if preceding.is_some()
                && arguments
                    .iter()
                    .any(|arg| arg.named_prefix.is_some() || arg.mode_marker.is_some())
            {
                return None;
            }
            let [first, second] = arguments.as_slice() else {
                return None;
            };
            let (scalar, callback, callback_slot) = match (
                reference(first.value) == Some(chosen),
                reference(second.value) == Some(chosen),
            ) {
                (false, true) => (first, second, 1),
                (true, false)
                    if arguments
                        .iter()
                        .all(|arg| arg.named_prefix.is_none() && arg.mode_marker.is_none()) =>
                {
                    (second, first, 0)
                }
                _ => return None,
            };
            let scalar_symbol = reference(scalar.value);
            if let Some(symbol) = scalar_symbol {
                if self.symbol_kind(symbol) != Some(SymbolKind::ValueParameter)
                    || !self.bindings.get(&symbol).is_some_and(|binding| {
                        binding.kind() == crate::ownership_checking::OwnershipBindingKind::Shared
                    })
                {
                    return None;
                }
            } else if !matches!(
                payload(scalar.value)?,
                Expression::Literal(crate::parser::LiteralKind::Integer(
                    crate::parser::IntegerLiteralKind::Unsuffixed
                ))
            ) {
                return None;
            }
            let typed = self.typed.call(self.unit_expression(call))?;
            let [first, second] = typed.arguments() else {
                return None;
            };
            if !matches!(typed.target(), UnitCallTarget::Declaration(_))
                || (preceding.is_some()
                    && self
                        .typed
                        .expression_type(self.unit_expression(scalar.value))
                        != Some([first, second][1 - callback_slot].parameter_type()))
                || !typed.instance().type_arguments().is_empty()
                || typed.aborts()
                || typed.receiver().is_some()
                || typed.borrow_return().is_some()
                || self.typed.types().get(typed.return_type())
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                || [*first, *second].iter().enumerate().any(|(i, a)| {
                    a.argument_index() != i
                        || a.parameter_index() != i
                        || a.mode() != ParameterMode::Borrow
                        || a.crosses_thread()
                })
                || self
                    .typed
                    .types()
                    .get([first, second][1 - callback_slot].parameter_type())
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                || !matches!(self.typed.types().get([first, second][callback_slot].parameter_type()), Some(UnitTypeKind::Function { parameters, return_type, .. }) if parameters.is_empty() && self.typed.types().get(*return_type)==Some(&UnitTypeKind::Builtin(BuiltinType::Unit)))
            {
                return None;
            }
            Some((
                call,
                scalar.value,
                scalar_symbol,
                callback.value,
                callback_slot,
                typed.target(),
            ))
        };
        let (call, scalar, scalar_symbol, callback, callback_slot, target) =
            parse_call(call_statement)?;
        let first_call = if let Some((first, middle)) = preceding {
            let (call, scalar, symbol, callback, slot, first_target) = parse_call(first)?;
            let symbol = symbol?;
            // The exact two-site contract keeps the original Shared formal first
            // and a Copyable integer literal last, with the same actual consumer.
            if scalar_symbol.is_some()
                || first_target != target
                || slot != callback_slot
                || slot != 1
                || !self.statement_live_after[first.index()].contains(&chosen)
                || !self.statement_live_after[middle.index()].contains(&chosen)
                || ![a_symbol, b_symbol].iter().all(|root| {
                    self.statement_live_after[first.index()].contains(root)
                        && self.statement_live_after[middle.index()].contains(root)
                })
            {
                return None;
            }
            Some((first, middle, call, scalar, symbol, callback, slot))
        } else {
            scalar_symbol?;
            None
        };
        let printed = |statement| {
            let id = statement_expression(statement)?;
            let fact = self.typed.call(self.unit_expression(id))?;
            let Expression::Call { arguments, .. } = payload(id)? else {
                return None;
            };
            let [arg] = arguments.as_slice() else {
                return None;
            };
            let Expression::String { parts } = payload(arg.value)? else {
                return None;
            };
            let [parameter] = fact.arguments() else {
                return None;
            };
            if !fact.prints_line()
                || fact.aborts()
                || fact.receiver().is_some()
                || fact.borrow_return().is_some()
                || self
                    .typed
                    .expression_falls_through(self.unit_expression(id))
                    != Some(true)
                || self.typed.types().get(fact.return_type())
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                || parameter.argument_index() != 0
                || parameter.parameter_index() != 0
                || parameter.mode() != ParameterMode::Borrow
                || parameter.crosses_thread()
                || parts
                    .iter()
                    .any(|part| matches!(part, StringPart::Error(_)))
            {
                return None;
            }
            Some((
                id,
                parts
                    .iter()
                    .filter_map(|part| match part {
                        StringPart::Interpolation { expression, .. } => Some(*expression),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
            ))
        };
        let (start, scalar_reads) = printed(between)?;
        let [scalar_read] = scalar_reads.as_slice() else {
            return None;
        };
        if Some(reference(*scalar_read)?)
            != first_call
                .map(|(_, _, _, _, symbol, _, _)| symbol)
                .or(scalar_symbol)
        {
            return None;
        }
        let first =
            if let Some((statement, middle, call, scalar, symbol, callback, slot)) = first_call {
                let (print, reads) = printed(middle)?;
                if !reads.is_empty() {
                    return None;
                }
                Some(FirstSite {
                    statement,
                    call: self.unit_expression(call),
                    scalar: (self.unit_expression(scalar), symbol),
                    callback: self.unit_expression(callback),
                    callback_slot: slot,
                    following_print: (middle, self.unit_expression(print)),
                })
            } else {
                None
            };
        let (_, root_reads) = printed(suffix)?;
        let [a_read, b_read] = root_reads.as_slice() else {
            return None;
        };
        let base = |id, root| {
            let Expression::Member {
                receiver,
                safe: false,
                ..
            } = payload(id)?
            else {
                return None;
            };
            // The receiver proves the backing source, but the ordinary planner
            // releases it only after the actual Member read, not its Name operand.
            (reference(*receiver)? == root).then(|| self.unit_expression(id))
        };
        Some(Site {
            scope,
            statements: [split_statement, call_statement],
            split: self.unit_expression(split),
            call: self.unit_expression(call),
            prefix: Some((between, self.unit_expression(start))),
            preformed: Some([(left, left_symbol), (right, right_symbol)]),
            idle_provider: None,
            when_condition: None,
            view_operand: Some(self.unit_expression(callback)),
            alias: None,
            initial: chosen,
            chosen,
            arms,
            capture: CapturePolicy::Shared,
            retained: Some(RetainedSite {
                prelude: [a, b, left, right],
                suffix,
                reads: [base(*a_read, a_symbol)?, base(*b_read, b_symbol)?],
                scalar: (self.unit_expression(scalar), scalar_symbol),
                first,
                callback_slot,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;
    use crate::ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoweringFacts};
    const SOURCE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_repeat.ko"
    ));
    const ESCAPE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_escape_rejected.ko"
    ));
    #[test]
    fn original_retained_alias_uses_real_call_loans_and_later_root_rows() {
        for rooted in [false, true] {
            let f = Fixture::standard_source("cb01-original.ko", SOURCE, rooted);
            let shared = f.shared();
            assert!(
                shared.diagnostics().is_empty(),
                "{:?}",
                shared.diagnostics()
            );
            assert!(shared.deferred().is_empty(), "{:?}", shared.deferred());
            let call =
                UnitExpressionId::new(f.source(0), f.expression(0, "invoke(times, selected)"));
            let raw = f.dataflow(&f.parts(&shared));
            let [raw_receipt] = raw.retained_aliases.as_slice() else {
                panic!("one actual completed retained planner receipt");
            };
            let expected_reads = ["a.marker", "b.marker"]
                .map(|member| UnitExpressionId::new(f.source(0), f.expression(0, member)));
            assert_eq!(
                raw_receipt.witness.site.retained.as_ref().unwrap().reads,
                expected_reads
            );
            for (arm, read) in raw_receipt.witness.site.arms.iter().zip(expected_reads) {
                let rows: Vec<_> = raw
                    .drops
                    .iter()
                    .filter(|row| row.target() == UnitDropTarget::Named(arm.source))
                    .collect();
                let [row] = rows.as_slice() else {
                    panic!("one ordinary root row: {rows:?}")
                };
                assert_eq!(row.point(), UnitDropPoint::AfterExpression(read));
            }
            let published = crate::ownership_checking::compilation_unit::retained_alias_cleanup::RetainedAliases::build(true,raw.retained_aliases,&raw.drops);
            assert!(
                published.call(call).is_some(),
                "the unmodified raw rows must seal before negative table tests"
            );
            let proof = shared
                .retained_alias_view(call)
                .expect("actual retained continuation");
            assert!(shared.conditional_alias_view(call).is_none());
            assert_eq!(shared.retained_alias_cleanup(proof.scope()), Some(proof));
            assert_eq!(proof.ordered_statements().count(), 8);
            assert_eq!(proof.callback_slot(), 1);
            assert_eq!(proof.view_end().call(), call);
            assert_eq!(proof.scalar_loan().call(), call);
            assert_ne!(proof.view_end().argument(), proof.scalar_loan().argument());
            assert_eq!(proof.flat_chosen().point(), UnitDropPoint::CallReturn(call));
            for (i, row) in proof.skipped_holders().iter().enumerate() {
                assert_eq!(
                    row.point(),
                    UnitDropPoint::BranchEntry {
                        control: proof.points().0,
                        branch: i
                    }
                );
                assert_eq!(
                    row.target(),
                    UnitDropTarget::Named(proof.preformed()[1 - i].1)
                );
                assert!(shared.drops().contains(row));
            }
            for ((root, row), read) in proof
                .arms()
                .iter()
                .zip(proof.root_drops())
                .zip(expected_reads)
            {
                assert_eq!(row.target(), UnitDropTarget::Named(root.1));
                assert_eq!(row.point(), UnitDropPoint::AfterExpression(read));
                assert_eq!(
                    shared
                        .drops()
                        .iter()
                        .filter(|actual| actual.target() == row.target())
                        .count(),
                    1
                );
                assert!(shared.drops().contains(row));
            }
            let bad = Fixture::standard_source("cb01-escape.ko", ESCAPE, rooted).shared();
            assert!(
                bad.diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0137")
            );
            assert!(bad.retained_aliases.is_empty());
        }
    }

    #[test]
    fn callback_first_retained_alias_uses_real_positional_call_loans() {
        let source = SOURCE
            .replace(
                "fun invoke(times: Int, action: () -> Unit)",
                "fun invoke(action: () -> Unit, times: Int)",
            )
            .replace("invoke(times, selected)", "invoke(selected, times)");
        assert_ne!(source, SOURCE);
        assert_eq!(
            source
                .replace(
                    "fun invoke(action: () -> Unit, times: Int)",
                    "fun invoke(times: Int, action: () -> Unit)"
                )
                .replace("invoke(selected, times)", "invoke(times, selected)"),
            SOURCE
        );
        for rooted in [false, true] {
            let f = Fixture::standard_source("cb01-callback-first.ko", &source, rooted);
            let shared = f.shared();
            assert!(
                shared.diagnostics().is_empty(),
                "{:?}",
                shared.diagnostics()
            );
            assert!(shared.deferred().is_empty(), "{:?}", shared.deferred());
            let call =
                UnitExpressionId::new(f.source(0), f.expression(0, "invoke(selected, times)"));
            let proof = shared
                .retained_alias_view(call)
                .expect("actual retained continuation with callback in positional slot zero");
            assert_eq!(proof.callback_slot(), 0);
            assert_eq!(shared.retained_alias_cleanup(proof.scope()), Some(proof));
            assert!(shared.conditional_alias_view(call).is_none());
            assert_eq!(proof.view_end().call(), call);
            assert_eq!(proof.scalar_loan().call(), call);
            let ast = f.parsed[0].ast();
            let call_node = ast.expressions().get(call.expression()).unwrap();
            let Expression::Call { arguments, .. } = call_node.payload() else {
                panic!("the authored call");
            };
            let [callback, scalar] = arguments.as_slice() else {
                panic!("exact positional pair");
            };
            assert_eq!(
                proof.view_end().argument(),
                UnitExpressionId::new(f.source(0), callback.value)
            );
            assert_eq!(
                proof.scalar_loan().argument(),
                UnitExpressionId::new(f.source(0), scalar.value)
            );
            assert_eq!(proof.flat_chosen().point(), UnitDropPoint::CallReturn(call));
            assert_eq!(proof.ordered_statements().count(), 8);
            for (i, row) in proof.skipped_holders().iter().enumerate() {
                assert_eq!(
                    row.point(),
                    UnitDropPoint::BranchEntry {
                        control: proof.points().0,
                        branch: i
                    }
                );
                assert_eq!(
                    row.target(),
                    UnitDropTarget::Named(proof.preformed()[1 - i].1)
                );
                assert!(shared.drops().contains(row));
            }
            for ((root, row), member) in proof
                .arms()
                .iter()
                .zip(proof.root_drops())
                .zip(["a.marker", "b.marker"])
            {
                let read = UnitExpressionId::new(f.source(0), f.expression(0, member));
                assert_eq!(row.target(), UnitDropTarget::Named(root.1));
                assert_eq!(row.point(), UnitDropPoint::AfterExpression(read));
                assert_eq!(
                    shared
                        .drops()
                        .iter()
                        .filter(|actual| actual.target() == row.target())
                        .count(),
                    1
                );
                assert!(shared.drops().contains(row));
            }
        }
    }

    #[test]
    fn two_sync_sites_seal_original_operands_and_only_the_terminal_holder_drop() {
        let source =
            super::super::super::tests::selected_capture_probe::cb01_two_sync_sites_source();
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("cb01-two-sites.ko", &source, rooted);
            let unit = fixture.source(0);
            let first =
                UnitExpressionId::new(unit, fixture.expression(0, "invoke(times, selected)"));
            let last = UnitExpressionId::new(unit, fixture.expression(0, "invoke(2, selected)"));
            let shared = fixture.shared();
            assert!(shared.diagnostics().is_empty());
            assert!(shared.deferred().is_empty());
            let proof = shared
                .retained_alias_view(last)
                .expect("sealed actual two-site continuation");
            let initial = proof.first_call().unwrap();
            assert_eq!(initial.call(), first);
            assert_eq!(shared.retained_alias_view(first), Some(proof));
            assert_eq!(shared.retained_alias_cleanup(proof.scope()), Some(proof));
            assert_eq!(proof.ordered_statements().count(), 10);
            assert_eq!(initial.callback_slot(), 1);
            assert_eq!(proof.callback_slot(), 1);
            assert_eq!(proof.points().1, last);
            let chosen = fixture.local(0, "selected");
            for loan in [
                initial.view_end(),
                initial.scalar_loan(),
                proof.view_end(),
                proof.scalar_loan(),
            ] {
                assert_eq!(
                    shared
                        .loans()
                        .iter()
                        .filter(|actual| *actual == loan)
                        .count(),
                    1
                );
            }
            assert!(
                matches!(initial.scalar_loan().target(),UnitLoanTarget::Place(place) if place.is_root() && place.root()!=chosen)
            );
            assert!(
                matches!(proof.scalar_loan().target(),UnitLoanTarget::Temporary(arg) if *arg==proof.scalar_loan().argument())
            );
            for loan in [initial.view_end(), proof.view_end()] {
                assert!(
                    matches!(loan.target(),UnitLoanTarget::Place(place) if place.is_root()&&place.root()==chosen)
                );
            }
            assert_eq!(proof.flat_chosen().point(), UnitDropPoint::CallReturn(last));
            assert_eq!(
                shared
                    .drops()
                    .iter()
                    .filter(|row| row.target() == UnitDropTarget::Named(chosen))
                    .collect::<Vec<_>>(),
                vec![&proof.flat_chosen()]
            );
            assert!(
                shared
                    .drops()
                    .iter()
                    .all(|row| row.point() != UnitDropPoint::CallReturn(first))
            );
            for (row, member) in proof.root_drops().iter().zip(["a.marker", "b.marker"]) {
                let read = UnitExpressionId::new(unit, fixture.expression(0, member));
                assert_eq!(row.point(), UnitDropPoint::AfterExpression(read));
                assert!(shared.drops().contains(row));
            }
        }
    }

    #[test]
    fn retained_alias_requires_original_shared_scalar_formal() {
        for rooted in [false, true] {
            for mode in ["own", "inout"] {
                // Preserve the exact eight authored statements, change only
                // the scalar parameter's mode. No caller is needed to test its
                // real source-level ownership binding and loan contract.
                let probe = SOURCE.split_once("fun main(): Unit").unwrap().0.replace(
                    "fun probe(left: Boolean, times: Int)",
                    &format!("fun probe(left: Boolean, {mode} times: Int)"),
                );
                let source = format!("{probe}fun main(): Unit {{}}");
                let fixture = Fixture::standard_source("cb01-scalar-mode.ko", &source, rooted);
                let shared = fixture.shared();
                assert!(
                    shared.diagnostics().is_empty(),
                    "{mode}: {:?}",
                    shared.diagnostics()
                );
                let call = UnitExpressionId::new(
                    fixture.source(0),
                    fixture.expression(0, "invoke(times, selected)"),
                );
                assert!(
                    shared.retained_alias_view(call).is_none(),
                    "{mode} scalar is outside this receipt"
                );
                let raw = fixture.dataflow(&fixture.parts(&shared));
                assert!(
                    raw.retained_aliases.is_empty(),
                    "no private retained proof for {mode}"
                );
            }
        }
    }

    #[test]
    fn retained_alias_publication_requires_unique_original_holder_rows() {
        for (index, duplicate) in [
            (0, false),
            (1, false),
            (2, false),
            (0, true),
            (1, true),
            (2, true),
        ] {
            let fixture = Fixture::standard_source("cb01-final-rows.ko", SOURCE, false);
            let shared = fixture.shared();
            let raw = fixture.dataflow(&fixture.parts(&shared));
            let [receipt] = raw.retained_aliases.as_slice() else {
                panic!("actual bounded receipt")
            };
            let [left, right] = receipt.skipped_holders;
            let row = [left, right, receipt.flat_chosen][index];
            let mut drops = raw.drops;
            let original = drops
                .iter()
                .position(|actual| *actual == row)
                .expect("actual ordinary published row");
            if duplicate {
                drops.push(row);
            } else {
                drops.remove(original);
            }
            let published=crate::ownership_checking::compilation_unit::retained_alias_cleanup::RetainedAliases::build(true,raw.retained_aliases,&drops);
            assert!(
                published.is_empty(),
                "row {index}, duplicated={duplicate}: late mismatch must fail closed"
            );
        }
    }
}
