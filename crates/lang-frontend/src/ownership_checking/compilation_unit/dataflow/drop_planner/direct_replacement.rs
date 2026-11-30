//! Private, source-qualified zero/current exhaustion using real predecessors.
mod declaration;
use super::*;
use crate::ownership_checking::{
    UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
};
use declaration::DirectShared;

pub type Row = (UnitDropPoint, Action);

/// First retirement, current element end and the two exhaustion sequences.
pub type DirectCleanupRows<'a> = (&'a [Row; 3], &'a Row, [&'a [Row]; 2]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Completion {
    Fallthrough,
    Continue(UnitExpressionId),
    Break(UnitExpressionId),
}

impl Completion {
    fn exit(self) -> crate::ownership_checking::UnitIterationExitKind {
        use crate::ownership_checking::UnitIterationExitKind as Exit;
        match self {
            Self::Fallthrough => Exit::Fallthrough,
            Self::Continue(jump) => Exit::Continue(jump),
            Self::Break(jump) => Exit::Break(jump),
        }
    }
}

pub(super) struct CommitCut {
    pub(super) old_closure: Option<ExpressionId>,
    pub(super) old_origin: Option<crate::source::Span>,
    pub(super) available_before: [bool; 2],
    pub(super) available_after: [bool; 2],
    pub(super) point: UnitDropPoint,
    pub(super) rows: Option<[Row; 3]>,
    pub(super) stop: super::action_source::ActionHandle,
}

/// Local verified cleanup and mandatory typed owner. Not a validated Unit
/// ownership object: even a successful seal does not discharge L0164.
/// Exact source-bound declaration and cleanup for a selected direct Shared holder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    declaration: DirectShared,
    reader_returns: Option<[Row; 2]>,
    site: crate::type_checking::UnitItemId,
    token: std::sync::Arc<()>,
    outer_skip: Option<OuterSkip>,
    first: [Row; 3],
    element_end: Row,
    completion: Completion,
    break_teardown: Option<Box<[Row; 3]>>,
    exhaustion: [Vec<Row>; 2],
    provider: crate::ownership_checking::UnitIterationOwnershipPlan,
    forms: [UnitExpressionId; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OuterSkip {
    condition: UnitExpressionId,
    flag: UnitSymbolId,
    release: Row,
}

impl Receipt {
    /// Optional qualified outer false cleanup, separate from an entered loop.
    pub fn outer_skip(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
        owner: crate::name_resolution::DeclarationId,
    ) -> Option<(UnitExpressionId, UnitSymbolId, &Row)> {
        self.authenticated_identity(typed, item, owner)?;
        self.outer_skip
            .as_ref()
            .map(|skip| (skip.condition, skip.flag, &skip.release))
    }

    pub(in crate::ownership_checking) fn owner_item(&self) -> crate::type_checking::UnitItemId {
        self.site
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn provider_id(
        &self,
    ) -> UnitStatementId {
        self.provider.descriptor().statement()
    }

    /// The actual source-qualified declaration, two ABI source forms and provider.
    pub fn authenticated_identity(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
        owner: crate::name_resolution::DeclarationId,
    ) -> Option<([UnitExpressionId; 2], [UnitSymbolId; 2], UnitStatementId)> {
        (std::sync::Arc::ptr_eq(&self.token, typed.analysis_owner())
            && self.site == item
            && self.declaration.owner == owner
            && self.reader_returns.is_some())
        .then_some((
            self.forms,
            self.declaration.captures.map(|capture| {
                let UnitClosureCaptureSource::Symbol(root) = capture.source() else {
                    unreachable!()
                };
                root
            }),
            self.provider.descriptor().statement(),
        ))
    }

    pub(super) fn seal_reader_returns(
        &mut self,
        stream: &super::action_source::ActionSource,
    ) -> Option<()> {
        if self.reader_returns.is_some() {
            return None;
        }
        let source = self.site.source_unit();
        let (first, second) = (&self.declaration.reader[0].1, &self.declaration.reader[1].1);
        let mut matches = [None, None];
        for (point, action) in stream.iter() {
            let Action::EndCallLoan(actual) = action else {
                continue;
            };
            for (i, expected) in [first, second].into_iter().enumerate() {
                if actual.call() == expected.call() {
                    let point = point.into_unit(source);
                    if actual != expected
                        || point != UnitDropPoint::CallReturn(expected.call())
                        || matches[i].replace((point, action.clone())).is_some()
                    {
                        return None;
                    }
                }
            }
        }
        let [Some(first), Some(second)] = matches else {
            return None;
        };
        self.reader_returns = Some([first, second]);
        Some(())
    }

    /// Backends may inspect only the exact declarations of the authenticated site.
    pub fn declarations(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
        owner: crate::name_resolution::DeclarationId,
    ) -> Option<
        [(
            UnitExpressionId,
            UnitStatementId,
            crate::type_checking::UnitTypeId,
            crate::ownership_checking::UnitClosureCaptureDescriptor,
        ); 2],
    > {
        self.authenticated_identity(typed, item, owner)?;
        Some(std::array::from_fn(|index| {
            let callable = self.declaration.callables[index];
            (
                callable.descriptor.expression(),
                callable.body,
                callable.ty,
                self.declaration.captures[index],
            )
        }))
    }

    /// Checked assignment, its actual RHS, and the final named invocation.
    pub fn expressions(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
        owner: crate::name_resolution::DeclarationId,
    ) -> Option<[UnitExpressionId; 3]> {
        self.authenticated_identity(typed, item, owner)?;
        Some([
            self.declaration.assignment,
            self.declaration.rhs,
            self.declaration.terminal,
        ])
    }

    /// Return the proven provider only for the same typed source scope.
    pub fn provider(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
        owner: crate::name_resolution::DeclarationId,
    ) -> Option<&crate::ownership_checking::UnitIterationOwnershipPlan> {
        self.authenticated_identity(typed, item, owner)?;
        Some(&self.provider)
    }

    /// The two source-qualified checked reader acquisitions, each matched to
    /// its own actual Planner CallReturn cleanup before release to the backend.
    pub fn reader_loans(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
        owner: crate::name_resolution::DeclarationId,
    ) -> Option<[&crate::ownership_checking::UnitLoanFact; 2]> {
        self.authenticated_identity(typed, item, owner)?;
        Some(self.declaration.reader.each_ref().map(|(_, loan)| loan))
    }

    /// Source-qualified explicit continue; a normal completed body has none.
    pub fn continued_at(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
        owner: crate::name_resolution::DeclarationId,
    ) -> Option<UnitExpressionId> {
        self.authenticated_identity(typed, item, owner)?;
        match self.completion {
            Completion::Fallthrough => None,
            Completion::Continue(jump) => Some(jump),
            Completion::Break(_) => None,
        }
    }

    /// Actual three actions for one explicit typed Break; terminal rows are
    /// already control-separated in the ordinary named action query.
    pub fn break_actions(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
        owner: crate::name_resolution::DeclarationId,
    ) -> Option<(UnitExpressionId, &[Row; 3])> {
        self.authenticated_identity(typed, item, owner)?;
        let Completion::Break(jump) = self.completion else {
            return None;
        };
        Some((jump, self.break_teardown.as_deref()?))
    }

    /// The actual first retirement, current element end and separate exhaustion rows.
    pub fn actions(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
        owner: crate::name_resolution::DeclarationId,
    ) -> Option<DirectCleanupRows<'_>> {
        self.authenticated_identity(typed, item, owner)?;
        Some((
            &self.first,
            &self.element_end,
            self.exhaustion.each_ref().map(Vec::as_slice),
        ))
    }
}

pub(in crate::ownership_checking::compilation_unit::dataflow) struct Watch {
    pub(super) outer: Option<super::skipped_direct::Outer>,
    pub(super) completion: Completion,
    pub(super) site: crate::type_checking::UnitItemId,
    pub(super) obstruction: crate::source::Span,
    pub(super) provider: UnitStatementId,
    pub(super) tail: StatementId,
    pub(super) terminal: UnitExpressionId,
    pub(super) assignment: UnitExpressionId,
    pub(super) holder: UnitSymbolId,
    pub(super) roots: [UnitSymbolId; 2],
    pub(super) formations: [UnitExpressionId; 2],
    pub(super) commits: Vec<CommitCut>,
    pub(super) result: Option<Result<Box<Receipt>, &'static str>>,
}

impl DropPlanner<'_, '_> {
    pub(super) fn observe_direct_exhaustion(
        &mut self,
        provider: UnitStatementId,
        body: StatementId,
        start: super::action_source::ActionHandle,
        zero: &ValueState,
        current: &ValueState,
    ) {
        let Some(mut watch) = self.direct_exhaustion.take() else {
            return;
        };
        if watch.provider == provider {
            watch.result = Some(if watch.completion != Completion::Fallthrough {
                Err("jump authorization cannot use normal body completion")
            } else if watch.result.is_some() {
                Err("duplicate provider checkpoint")
            } else {
                let stop = self.iteration_actions.finite_cleanup_checkpoint();
                let normal = self
                    .iteration_actions
                    .exact_cleanup_cut::<1>([&start, &stop], provider.source_unit());
                if normal
                    != Some([(
                        UnitDropPoint::AfterStatement(UnitStatementId::new(
                            provider.source_unit(),
                            body,
                        )),
                        Action::EndElement(provider),
                    )])
                {
                    Err("fallthrough element end")
                } else {
                    let [element_end] = normal.expect("exactly one observed element end");
                    self.seal_direct_exhaustion(
                        &watch,
                        &start,
                        element_end,
                        [Some(zero), Some(current)],
                        None,
                    )
                }
            });
        }
        self.direct_exhaustion = Some(watch);
    }

    pub(super) fn observe_direct_continue(&mut self, provider: UnitStatementId, zero: &ValueState) {
        if !self.direct_exhaustion.as_ref().is_some_and(|watch| {
            watch.provider == provider && matches!(watch.completion, Completion::Continue(_))
        }) {
            return;
        }
        let Some(mut watch) = self.direct_exhaustion.take() else {
            return;
        };
        if watch.provider == provider
            && let Completion::Continue(jump) = watch.completion
        {
            watch.result = Some((|| {
                if watch.result.is_some() {
                    return Err("duplicate or wrong traversal completion");
                }
                let cut = self
                    .completed_continue
                    .as_mut()
                    .ok_or("missing jump watcher")?;
                if cut.jump != jump || cut.provider != provider || watch.outer.is_some() {
                    return Err("foreign Continue completion");
                }
                let (start, current, element_end) = cut
                    .continued
                    .take()
                    .ok_or("missing authenticated Continue cut")?;
                self.seal_direct_exhaustion(
                    &watch,
                    &start,
                    element_end,
                    [Some(zero), Some(&current)],
                    None,
                )
            })());
        }
        self.direct_exhaustion = Some(watch);
    }

    pub(super) fn seal_direct_break(&mut self, provider: UnitStatementId, zero: &ValueState) {
        if !self.direct_exhaustion.as_ref().is_some_and(|watch| {
            watch.provider == provider && matches!(watch.completion, Completion::Break(_))
        }) {
            return;
        }
        let Some(mut watch) = self.direct_exhaustion.take() else {
            return;
        };
        watch.result = Some((|| {
            let Completion::Break(jump) = watch.completion else {
                return Err("Break mode");
            };
            let mut cut = self.completed_break.take().ok_or("actual Break watcher")?;
            if watch.result.is_some()
                || !cut.zero
                || cut.jump != jump
                || cut.provider != provider
                || cut.forms != watch.formations
                || cut.roots != watch.roots
                || cut.holder != watch.holder
                || cut.tail != watch.tail
                || cut.terminal != watch.terminal
                || watch.outer.is_some()
            {
                return Err("exact separate Break role identities");
            }
            let start = cut.start.take().ok_or("real Break start")?;
            let checked = cut.result.take().ok_or("real Break terminal")??;
            self.seal_direct_exhaustion(
                &watch,
                &start,
                checked.teardown[0].clone(),
                [Some(zero), None],
                Some(checked),
            )
        })());
        self.direct_exhaustion = Some(watch);
    }

    fn seal_direct_exhaustion(
        &mut self,
        watch: &Watch,
        element_start: &super::action_source::ActionHandle,
        element_end: Row,
        lanes: [Option<&ValueState>; 2],
        broken: Option<super::completed_break::Receipt>,
    ) -> Result<Box<Receipt>, &'static str> {
        let provider = watch.provider;
        let source = provider.source_unit();
        let retired = [watch.holder, watch.roots[0], watch.roots[1]];
        let checked = self
            .checker
            .iterations
            .get(&provider)
            .ok_or("provider plan")?;
        if !matches!(
            checked.descriptor().binding(),
            crate::type_checking::UnitSequentialIterationBinding::Discard
        ) || retired.iter().any(|id| id.source_unit() != source)
            || watch.site.source_unit() != source
            || watch.terminal.source_unit() != source
            || watch.formations.iter().any(|id| id.source_unit() != source)
        {
            return Err("qualification");
        }
        let ast = self.checker.parsed.ast();
        let item = ast
            .items()
            .get(watch.site.item())
            .map_err(|_| "qualified function")?;
        let item_span = item.span();
        let inside = |span: crate::source::Span| {
            span.source_id() == item_span.source_id()
                && item_span.start() <= span.start()
                && item_span.end() >= span.end()
        };
        if !inside(watch.obstruction)
            || ![provider.statement(), watch.tail].into_iter().all(|id| {
                ast.statements()
                    .get(id)
                    .is_ok_and(|node| inside(node.span()))
            })
            || ![
                watch.assignment,
                watch.terminal,
                watch.formations[0],
                watch.formations[1],
            ]
            .into_iter()
            .all(|id| {
                ast.expressions()
                    .get(id.expression())
                    .is_ok_and(|node| inside(node.span()))
            })
        {
            return Err("outside qualified function");
        }
        let provider_template = checked.clone();
        let assignment = self
            .checker
            .typed
            .assignment(watch.assignment)
            .ok_or("checked assignment")?;
        let target = assignment.target();
        let target_node = self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(target.expression())
            .map_err(|_| "target")?;
        let normal = watch.assignment.source_unit() == source
            && target.source_unit() == source
            && matches!(target_node.payload(), Expression::Name)
            && assignment.operator() == crate::parser::AssignmentOperator::Assign
            && assignment.falls_through()
            && self.checker.reference_symbol(target_node.span()) == Some(watch.holder);
        if !normal {
            return Err("non-normal or unrelated assignment");
        }
        let [cut] = watch.commits.as_slice() else {
            return Err("missing or duplicate RHS commitment");
        };
        let origin = |state: &ValueState, symbol| {
            state
                .position(symbol)
                .map(|index| state.values[index].origin)
        };
        let rhs = UnitDropPoint::AfterExpression(assignment.value());
        let first_child = (
            rhs,
            Action::EndCaptureLoan {
                closure: watch.formations[0],
                source: UnitClosureCaptureSource::Symbol(watch.roots[0]),
            },
        );
        let old_holder =
            origin(lanes[0].ok_or("real zero lane")?, watch.holder).ok_or("zero holder origin")?;
        let old_root =
            origin(lanes[0].ok_or("real zero lane")?, watch.roots[0]).ok_or("zero xs origin")?;
        let valid_first = |rows: &[Row; 3], point, xs| {
            point == rhs
                && rows[0] == first_child
                && drop_at(&rows[1], point, watch.holder, old_holder)
                && drop_at(&rows[2], point, xs, old_root)
        };
        let rows = cut.rows.as_ref().ok_or("three real RHS cleanup rows")?;
        if cut.old_closure != Some(watch.formations[0].expression())
            || cut.old_origin != Some(old_holder)
            || cut.available_before != [true, true]
            || cut.available_after != [false, true]
            || !(cut.stop.same_record(element_start) || cut.stop.precedes(element_start))
            || !valid_first(rows, cut.point, watch.roots[0])
        {
            return Err("first-retirement seal");
        }
        let mut swapped = (*rows).clone();
        swapped.swap(0, 1);
        if valid_first(&swapped, cut.point, watch.roots[0])
            || valid_first(rows, cut.point, watch.roots[1])
            || valid_first(
                rows,
                UnitDropPoint::CallReturn(watch.terminal),
                watch.roots[0],
            )
        {
            return Err("wrong owner, order or timing was authorized");
        }
        let mut exhaustion = [Vec::new(), Vec::new()];
        for (side, state) in lanes.into_iter().enumerate() {
            if side == 1
                && let Some(entered) = &broken
            {
                // Taken Break independently reached this original terminal;
                // no provider is available to a nonzero exhaustion worker.
                exhaustion[1] = entered.terminal.to_vec();
                continue;
            }
            let state = state.ok_or("actual normal completed lane")?;
            let formation = watch.formations[side];
            let selected = watch.roots[side];
            let unselected = watch.roots[1 - side];
            let actual = state.closures.get(&watch.holder).copied();
            let availability = retired.map(|symbol| state.position(symbol).is_some());
            let frame = Self::direct_exhaustion_frame(provider, state);
            if actual != Some(formation.expression()) {
                return Err(if side == 0 {
                    "zero selected holder"
                } else {
                    "completed selected holder"
                });
            }
            if availability != [true, side == 0, true] {
                return Err(if side == 0 {
                    "zero owner availability"
                } else {
                    "completed owner availability"
                });
            }
            if !frame {
                return Err(if side == 0 {
                    "zero frame phase"
                } else {
                    "completed frame phase"
                });
            }
            let stream = self
                .plan_exhaustion_suffix(provider, watch.tail, state.clone(), retired)
                .ok_or("worker suffix")?;
            let exit = UnitDropPoint::LoopExit(provider);
            let terminal = UnitDropPoint::CallReturn(watch.terminal);
            let rows = if side == 0 {
                stream.exact_worker_cleanups::<6>(source).map(Vec::from)
            } else {
                stream.exact_worker_cleanups::<5>(source).map(Vec::from)
            }
            .ok_or("worker coverage")?;
            let (edge, cleanup) = rows.split_at(if side == 0 { 3 } else { 2 });
            let holder_origin = origin(state, watch.holder).ok_or("terminal holder origin")?;
            let selected_origin = origin(state, selected).ok_or("terminal root origin")?;
            let [child, holder, backing] = cleanup else {
                return Err("wrong terminal width");
            };
            if edge[0] != (exit, Action::FinishProvider(provider))
                || edge[1] != (exit, Action::EndSource(provider))
                || (side == 0
                    && !drop_at(
                        &edge[2],
                        exit,
                        unselected,
                        origin(state, unselected).ok_or("zero unused ys origin")?,
                    ))
                || *child
                    != (
                        terminal,
                        Action::EndCaptureLoan {
                            closure: formation,
                            source: UnitClosureCaptureSource::Symbol(selected),
                        },
                    )
                || !drop_at(holder, terminal, watch.holder, holder_origin)
                || !drop_at(backing, terminal, selected, selected_origin)
            {
                eprintln!("direct replacement side {side}: {rows:?}");
                return Err("worker action seal");
            }
            exhaustion[side] = rows;
        }
        Ok(Box::new(Receipt {
            declaration: DirectShared::collect(self.checker, watch)
                .ok_or("named callable declarations")?,
            reader_returns: None,
            outer_skip: None,
            site: watch.site,
            token: self.checker.typed.analysis_owner().clone(),

            first: (*rows).clone(),
            element_end,
            completion: watch.completion,
            break_teardown: broken.map(|entered| Box::new(entered.teardown)),
            exhaustion,
            provider: provider_template,
            forms: watch.formations,
        }))
    }
}

fn drop_at(
    row: &Row,
    point: UnitDropPoint,
    named: UnitSymbolId,
    origin: crate::source::Span,
) -> bool {
    matches!(row, (at, Action::Drop(fact)) if *at == point && fact.point() == point
        && fact.target() == UnitDropTarget::Named(named) && fact.value_origin() == origin
        && !fact.is_conditional_temporary())
}

mod intake;
pub(in crate::ownership_checking::compilation_unit::dataflow) use intake::recognize;
mod mirror;
pub(in crate::ownership_checking::compilation_unit::dataflow) use mirror::Projection;
