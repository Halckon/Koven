//! Exact comma-when callable dispatch with source-bound prefix and terminal cleanup.
use super::*;
use crate::ssa::refine::conditional_alias::alias_if;
use lang_frontend::ownership_checking::{UnitCommaWhenCleanup, UnitDropFact};

impl Builder<'_, '_> {
    pub(super) fn lower_comma_when(
        &mut self,
        scope: UnitStatementId,
        statements: &[StatementId],
        proof: &UnitCommaWhenCleanup,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let [first, gate] = proof.selectors();
        let call = proof.call();
        let [skip, take, miss] = proof.paths();
        if proof.scope() != scope
            || !statements
                .iter()
                .copied()
                .eq(proof.statements().map(UnitStatementId::statement))
            || [
                first,
                gate,
                call,
                skip.formation(),
                take.formation(),
                miss.formation(),
            ]
            .into_iter()
            .any(|id| id.source_unit() != self.inputs.source_unit)
            || skip.formation() != miss.formation()
            || skip.formation() == take.formation()
            || skip.backing() != miss.backing()
            || skip.backing() == take.backing()
            || !self.loops.is_empty()
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
            || self.shared_wrapper_parent.is_some()
        {
            return Err(missing());
        }
        for path in proof.paths() {
            let plan = self
                .inputs
                .callables
                .get(&path.formation())
                .ok_or_else(missing)?;
            let [capture] = plan.captures.as_slice() else {
                return Err(missing());
            };
            if capture.symbol != path.backing()
                || capture.mode != lang_frontend::ownership_checking::ClosureCaptureMode::Shared
                || capture.effect != lang_frontend::ownership_checking::ClosureCaptureEffect::Borrow
            {
                return Err(missing());
            }
        }
        let terminal = self.checked_when_rows(&[proof.terminal()], false, span)?;
        let skipped = self.checked_when_rows(skip.early(), false, span)?;
        let missed = self.checked_when_rows(miss.early(), false, span)?;
        // Gate-true early rows have real planner origins, but the merged Unit
        // can suppress both. Never fabricate ordinals for absent rows.
        let replaced = self.checked_when_rows(take.early(), true, span)?;
        let [old_row, xs_row] = take.early() else {
            return Err(missing());
        };
        let old_point = UnitDropPoint::BranchEntry {
            control: gate,
            branch: 0,
        };
        if old_row.target() != UnitDropTarget::Named(proof.old())
            || xs_row.target() != UnitDropTarget::Named(skip.backing())
            || old_row.point() != old_point
            || xs_row.point() != old_point
            || proof.terminal().point() != UnitDropPoint::CallReturn(call)
        {
            return Err(missing());
        }

        let old = skip.formation();
        let prior = self.form_callable(old.expression(), self.node(old.expression())?.1)?;
        self.temporaries.remove(&old);
        let (gate_expr, gate_span) = self.node(gate.expression())?;
        let (gate_input, _) = alias_if(&gate_expr).ok_or_else(missing)?;
        let first_span = self.node(first.expression())?.1;
        let call_span = self.node(call.expression())?.1;
        let [already, evaluate_gate] = [self.body.block(), self.body.block()];
        let [gate_true, gate_false] = [self.body.block(), self.body.block()];
        let joined = self.body.block();

        self.condition_for_control(first.expression(), already, evaluate_gate, first_span)?;
        let mark = self.enter(already);
        self.emit_drops(&skipped)?;
        self.finish_drops(&skipped);
        self.finish_comma_when_path(prior, skip.backing(), call_span)?;
        self.leave(mark, span)?;
        self.goto(joined, call_span)?;

        let mark = self.enter(evaluate_gate);
        self.condition_for_control(gate_input, gate_true, gate_false, gate_span)?;
        self.leave(mark, span)?;
        let mark = self.enter(gate_true);
        self.push(ROp::Drop { owner: prior }, Vec::new(), gate_span)?;
        self.drop_when_backing(skip.backing(), gate_span)?;
        self.finish_drops(&replaced);
        let formed = take.formation();
        let next = self.form_callable(formed.expression(), self.node(formed.expression())?.1)?;
        self.temporaries.remove(&formed);
        self.finish_comma_when_path(next, take.backing(), call_span)?;
        self.leave(mark, span)?;
        self.goto(joined, call_span)?;

        let mark = self.enter(gate_false);
        self.emit_drops(&missed)?;
        self.finish_drops(&missed);
        self.finish_comma_when_path(prior, miss.backing(), call_span)?;
        self.leave(mark, span)?;
        self.goto(joined, call_span)?;
        self.finish_drops(&terminal);
        let mark = self.enter(joined);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }

    fn checked_when_rows(
        &self,
        facts: &[UnitDropFact],
        private_ok: bool,
        span: Span,
    ) -> Result<Vec<(usize, UnitDropTarget, Span)>, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let first = facts.first().ok_or_else(missing)?.point();
        if facts.iter().any(|row| row.point() != first) {
            return Err(missing());
        }
        let rows = self.collect_drops(first);
        if rows.is_empty() && private_ok {
            return Ok(rows);
        }
        if rows.len() != facts.len()
            || !rows
                .iter()
                .zip(facts)
                .all(|(row, fact)| self.inputs.exact_drop_ordinal(fact) == Some(row.0))
        {
            return Err(missing());
        }
        Ok(rows)
    }

    fn finish_comma_when_path(
        &mut self,
        callable: Slot,
        backing: UnitSymbolId,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.push(
            ROp::CallableInvoke {
                callable,
                arguments: Vec::new(),
            },
            Vec::new(),
            span,
        )?;
        self.push(ROp::Drop { owner: callable }, Vec::new(), span)?;
        self.drop_when_backing(backing, span)
    }

    fn drop_when_backing(
        &mut self,
        backing: UnitSymbolId,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.sync_dead();
        let Some(&owner) = self
            .bindings
            .get(&backing)
            .filter(|_| !self.dead.contains(&backing))
        else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        self.push(ROp::Drop { owner }, Vec::new(), span)?;
        self.dead.insert(backing);
        Ok(())
    }
}

#[cfg(test)]
const SOURCE: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, first: Boolean, gate: Boolean) { var f: () -> Unit = { read(xs) }\nval g: () -> Unit = when { first, if (gate) { block { f = ({ read(ys) }) }\ntrue } else false -> f\nelse -> f }\nval used = g() }";

#[test]
fn exact_comma_when_default_preserves_guard_and_retires_the_selected_backing() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::ownership_checking::UnitLoweringFacts;
    for rooted in [false, true] {
        for changed in [
            SOURCE.replace("read(ys)", "read(xs)"),
            SOURCE.replace("val used = g()", "val used = g()\nval again = g()"),
        ] {
            let unit = if rooted {
                UnitSource::analyze_rooted("comma-when-invalid.ko", &changed)
            } else {
                UnitSource::analyze("comma-when-invalid.ko", &changed)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let source = unit.names().names().index().source_units()[0].id();
            assert!(unit.parsed().ast().statements().iter().all(|(id, _)| {
                unit.ownership()
                    .comma_when_cleanup(UnitStatementId::new(source, id))
                    .is_none()
            }));
        }

        {
            use crate::native_tests::boxed_enum_tests::{
                assert_success, run_counted_allocations_in_order,
            };
            let visible = SOURCE.replace("fun read(xs: List<Int>) {}",
                "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"left\") } else { println(\"right\") } }");
            let executable = format!(
                "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true, true); run(listOf(7), listOf(9), true, false); run(listOf(7), listOf(9), false, true); run(listOf(7), listOf(9), false, false) }}"
            );
            let unit = if rooted {
                UnitSource::analyze_rooted("comma-when-native.ko", &executable)
            } else {
                UnitSource::analyze("comma-when-native.ko", &executable)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let entry = unit.declaration(
                "entry",
                lang_frontend::name_resolution::SymbolKind::Function,
            );
            let (program, entry) = unit.lower_entry(entry).unwrap();
            let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            assert_success(
                &run_counted_allocations_in_order(&llvm, &[1, 0, 3, 2, 4, 5, 7, 6]),
                b"left\nleft\nright\nleft\n",
            );
        }
    }
}

#[test]
fn exact_comma_when_traces_the_same_physical_capture_and_terminal_drop() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("comma-when.ko", SOURCE)
        } else {
            UnitSource::analyze("comma-when.ko", SOURCE)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let entry = unit.declaration("run", lang_frontend::name_resolution::SymbolKind::Function);
        let (program, entry) = unit.lower_entry(entry).unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();

        use crate::ssa::model::{
            ClosureCaptureOperand, Edge, EntityId, LoanKind, Operation, PlaceAccess, TerminatorKind,
        };
        let f = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let start = f.block(f.entry_block().unwrap()).unwrap();
        let [
            EntityId::Value(xs),
            EntityId::Value(ys),
            EntityId::Loan(first),
            EntityId::Loan(gate),
        ] = start.parameters.as_slice()
        else {
            panic!("original typed inputs");
        };
        let trace = |mut entity, path: &[&Edge]| {
            for edge in path.iter().rev() {
                let target = f.block(edge.target).unwrap();
                if let Some(index) = target
                    .parameters
                    .iter()
                    .position(|parameter| *parameter == entity)
                {
                    entity = edge.arguments[index];
                }
            }
            entity
        };
        let defining = |value| {
            f.instructions
                .iter()
                .find(|inst| inst.results.contains(&value))
                .unwrap()
        };
        let backing_for = |env, path: &[&Edge]| {
            let ctor = defining(trace(EntityId::Value(env), path));
            let Operation::ClosureConstruct { captures, .. } = &ctor.operation else {
                panic!("invoked concrete closure");
            };
            let [ClosureCaptureOperand::Shared(capture)] = captures.as_slice() else {
                panic!("one actual shared capture");
            };
            let borrow = defining(trace(EntityId::Loan(*capture), path));
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = borrow.operation
            else {
                panic!("real source loan");
            };
            let root = defining(trace(EntityId::Place(place), path));
            let Operation::RootPlace { owner } = root.operation else {
                panic!("direct root place");
            };
            trace(EntityId::Value(owner), path)
        };
        let split = |id, selector, path: &[&Edge]| {
            let block = f.block(id).unwrap();
            let TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } = &block.terminator.as_ref().unwrap().kind
            else {
                panic!("real branch");
            };
            let read = f
                .instructions
                .iter()
                .find(|inst| inst.results == [EntityId::Value(*condition)])
                .unwrap();
            assert_eq!(
                read.block, block.id,
                "selector initialized in actual branch"
            );
            let Operation::Read {
                source: PlaceAccess::Loan(source),
            } = read.operation
            else {
                panic!("selector is not a loan read: {:?}", read.operation);
            };
            assert_eq!(
                trace(EntityId::Loan(source), path),
                EntityId::Loan(selector)
            );
            [when_true, when_false]
        };
        let [first_hit, later] = split(start.id, *first, &[]);
        let [gate_hit, gate_miss] = split(later.target, *gate, &[later]);
        let reads_gate = |block: &crate::ssa::model::Block, path: &[&Edge]| {
            block
                .instructions
                .iter()
                .filter(|id| {
                    matches!(f.instruction(**id).unwrap().operation,
                        Operation::Read { source: PlaceAccess::Loan(src) }
                        if trace(EntityId::Loan(src), path) == EntityId::Loan(*gate))
                })
                .count()
        };
        assert_eq!(reads_gate(start, &[]), 0);
        assert_eq!(reads_gate(f.block(later.target).unwrap(), &[later]), 1);
        let mut joined = None;
        for (path, unused, selected) in [
            (vec![first_hit], *ys, *xs),
            (vec![later, gate_hit], *xs, *ys),
            (vec![later, gate_miss], *ys, *xs),
        ] {
            let b = f.block(path.last().unwrap().target).unwrap();
            assert_eq!(reads_gate(b, &path), 0);
            let ops = b
                .instructions
                .iter()
                .map(|id| &f.instruction(*id).unwrap().operation)
                .collect::<Vec<_>>();
            let calls = ops
                .iter()
                .enumerate()
                .filter_map(|(i, op)| match op {
                    Operation::CallableInvoke {
                        callable,
                        arguments,
                    } if arguments.is_empty() => Some((i, *callable)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let [(invoked, env)] = calls.as_slice() else {
                panic!("the real g() call executes once");
            };
            assert_eq!(backing_for(*env, &path), EntityId::Value(selected));
            let env = trace(EntityId::Value(*env), &path);
            let env_drops = ops
                .iter()
                .enumerate()
                .filter_map(|(i, op)| match op {
                    Operation::Drop { owner } if trace(EntityId::Value(*owner), &path) == env => {
                        Some(i)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let [env_drop] = env_drops.as_slice() else {
                panic!("same actual g environment retires once");
            };
            let releases = ops
                .iter()
                .enumerate()
                .filter_map(|(i, op)| match op {
                    Operation::Drop { owner } => {
                        let owner = trace(EntityId::Value(*owner), &path);
                        (owner == EntityId::Value(*xs) || owner == EntityId::Value(*ys))
                            .then_some((i, owner))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let [(early, original), (late, backing)] = releases.as_slice() else {
                panic!("two actual List releases");
            };
            assert_eq!(
                (*original, *backing),
                (EntityId::Value(unused), EntityId::Value(selected))
            );
            assert!(*early < *invoked && invoked < env_drop && env_drop < late);
            let TerminatorKind::Branch(edge) = &b.terminator.as_ref().unwrap().kind else {
                panic!("Unit-only join after path cleanup");
            };
            assert!(edge.arguments.is_empty());
            if let Some(join) = joined {
                assert_eq!(join, edge.target);
            } else {
                joined = Some(edge.target);
            }
        }
        let join = f.block(joined.unwrap()).unwrap();
        assert!(join.parameters.is_empty() && reads_gate(join, &[]) == 0);
        assert!(join.instructions.iter().all(|id| !matches!(
            f.instruction(*id).unwrap().operation,
            Operation::Drop { .. }
        )));
    }
}
