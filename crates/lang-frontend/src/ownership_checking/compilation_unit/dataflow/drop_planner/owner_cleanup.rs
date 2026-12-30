//! Named-owner destruction: protections, actual removal, capture cleanup and ordered fact publication.
//! Exit selection and liveness remain with the enclosing planner; no observation changes execution.
use super::{
    DropPlanner, ExpressionId, OwnedValue, PlannerDropFact, PlannerDropPoint, PlannerDropTarget,
    UnitSymbolId, ValueState, action_source, inherited_shared_site,
};
use crate::{
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource},
    parser::{Expression, VariableKind},
    source::Span,
};

pub(super) enum OwnerTeardown {
    Captured {
        wrapper: ExpressionId,
        source: UnitClosureCaptureSource,
    },
    Named {
        symbol: UnitSymbolId,
        _closure: Option<ExpressionId>,
    },
}

impl OwnerTeardown {
    pub(super) fn fact(&self, point: PlannerDropPoint, origin: Span) -> PlannerDropFact {
        let target = match *self {
            Self::Captured { wrapper, source } => PlannerDropTarget::Captured {
                closure: wrapper,
                source,
            },
            Self::Named { symbol, .. } => PlannerDropTarget::Named(symbol),
        };
        PlannerDropFact::new(point, target, origin)
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn drop_named(
        &mut self,
        point: PlannerDropPoint,
        symbol: UnitSymbolId,
        state: &mut ValueState,
    ) {
        self.drop_named_with_binding_drop(point, symbol, state, None);
    }

    pub(super) fn drop_named_with_binding_drop(
        &mut self,
        point: PlannerDropPoint,
        symbol: UnitSymbolId,
        state: &mut ValueState,
        cause: Option<action_source::BindingDropCause>,
    ) {
        if self
            .common_backing
            .protects(symbol, point.into_unit(self.checker.source_unit))
        {
            return;
        }
        if self.call_return_copy_source == Some(symbol)
            || self.borrow_source_protected(symbol, state)
            || state.capture_borrow_protects(symbol)
            || inherited_shared_site::protects(state, symbol)
        {
            return;
        }
        // A provider keeps its source even without a later explicit source read.
        // Control-transfer cleanup must finish that provider before releasing the root.
        if state
            .iterations
            .iter()
            .any(|frame| frame.source_root == Some(symbol))
        {
            return;
        }
        if !matches!(point, PlannerDropPoint::ControlTransfer(_))
            && (state
                .pending_borrows
                .iter()
                .any(|(_, root)| *root == symbol)
                || self.has_live_shared_capture(state, symbol))
        {
            return;
        }
        if state.replacements.contains(&symbol) {
            // 与单文件 planner 一致：RHS 放弃时清理，内层 loop 跳转保留外层旧值。
            let leaving = match point {
                PlannerDropPoint::ControlTransfer(expression) => self
                    .checker
                    .parsed
                    .ast()
                    .expressions()
                    .get(expression)
                    .is_ok_and(|node| {
                        // `?` 与 `return` 一样离开整个函数，RHS 未完成，旧值必须在此清理。
                        matches!(
                            node.payload(),
                            Expression::Return { .. } | Expression::Propagate { .. }
                        ) || (matches!(
                            node.payload(),
                            Expression::Break { .. } | Expression::Continue { .. }
                        ) && self.loop_boundaries.last().is_some_and(|depth| {
                            state
                                .position(symbol)
                                .is_some_and(|index| state.values[index].scope_depth > *depth)
                        }))
                    }),
                _ => false,
            };
            if !leaving {
                return;
            }
        }
        let closure = state.take_closure(symbol);
        if state.is_conditional(symbol) {
            self.record_conditional_drop(point, symbol);
        }
        if let Some(value) = state.remove_value(symbol) {
            self.drop_owned_value_with_binding_drop(point, value, closure, state, cause);
            if let Some(closure) = closure
                && self.checker.branch_release_holders.contains(&symbol)
            {
                let mut captures = self.checker.captures_of(closure).peekable();
                if captures.peek().is_some()
                    && captures.all(|capture| {
                        capture.mode() == ClosureCaptureMode::Shared
                            && capture.effect() == ClosureCaptureEffect::Borrow
                    })
                {
                    state.remember_shared_retirement(symbol, self.checker.unit_expression(closure));
                }
            }
        }
    }

    /// 登记函数正在交付的结果表达式，返回外层登记供调用方恢复。
    pub(super) fn enter_returned_value(
        &mut self,
        mut value: ExpressionId,
    ) -> Result<Option<ExpressionId>, crate::ownership_checking::OwnershipCheckingError> {
        while let Expression::Group { expression } = self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(value)?
            .payload()
        {
            value = *expression;
        }
        Ok(self.returned_value.replace(value))
    }

    /// `return a ?: b`：左侧非空时 `b` 没有移走，由函数出口按声明逆序析构。Elvis 求值后立即进入
    /// 该出口，因此它若是最后声明、最先析构的值，在非空分支出口析构次序不变，合流后两边都不再持有它。
    /// 更早声明的值不能提前，仍留给合流判定（SPEC-1569）。
    pub(super) fn settle_returned_fallback(
        &mut self,
        elvis: ExpressionId,
        present: &mut ValueState,
        absent: &ValueState,
    ) {
        if self.returned_value != Some(elvis)
            || present.lambda.is_some()
            || !present.iterations.is_empty()
            || !present.pending_temporaries.is_empty()
        {
            return;
        }
        while let Some(symbol) = present.values.last().map(|value| value.symbol)
            && absent.position(symbol).is_none()
        {
            self.drop_named(
                PlannerDropPoint::BranchExit {
                    control: elvis,
                    branch: 0,
                },
                symbol,
                present,
            );
            if present.position(symbol).is_some() {
                return;
            }
        }
    }

    /// 赋值右侧推迟释放目标旧值。若只有部分分支移走了旧值，合流后不再有唯一 owner 可交给
    /// 赋值提交，因此仍持有它的分支在出口释放。各分支都未移走时照旧由提交释放。
    pub(super) fn settle_replaced_exits(
        &mut self,
        control: ExpressionId,
        branches: &[usize],
        exits: &mut [ValueState],
    ) {
        debug_assert_eq!(branches.len(), exits.len());
        let Some(replacements) = exits.first().map(|state| state.replacements.clone()) else {
            return;
        };
        for symbol in replacements {
            let retained = exits
                .iter()
                .filter(|state| state.position(symbol).is_some())
                .count();
            if retained == 0 || retained == exits.len() {
                continue;
            }
            for (branch, state) in branches.iter().zip(exits.iter_mut()) {
                // 分支结果已求值；暂时解除推迟，其余保护条件仍由 drop_named_asap 判断。
                let deferred = std::mem::take(&mut state.replacements);
                self.drop_named_asap(
                    PlannerDropPoint::BranchExit {
                        control,
                        branch: *branch,
                    },
                    symbol,
                    state,
                );
                state.replacements = deferred;
            }
        }
    }

    /// SPEC-1334：`if (o != null) consume(o)` 只在非空分支移走 owner。空值分支上的 owner
    /// 必为 null，在该分支出口释放不会触发 `deinit`，合流后两边都不再持有它。
    /// 条件不是直接判空，或绑定可能被重新赋值时，不能这样断定，仍交给合流判定。
    pub(super) fn settle_null_exit(&mut self, control: ExpressionId, exits: [&mut ValueState; 2]) {
        let nodes = self.checker.parsed.ast().expressions();
        let Ok(Expression::If { condition, .. }) = nodes.get(control).map(|node| node.payload())
        else {
            return;
        };
        let mut root = *condition;
        while let Ok(Expression::Group { expression }) = nodes.get(root).map(|node| node.payload())
        {
            root = *expression;
        }
        let Some(fact) = self
            .checker
            .typed
            .null_comparison(self.checker.unit_expression(root))
        else {
            return;
        };
        let symbol = fact.symbol();
        if self.checker.variable_kinds.get(&symbol) == Some(&VariableKind::Var) {
            return;
        }
        let [then_state, else_state] = exits;
        let (branch, null_state, present) = if fact.non_null_when_true() {
            (1, else_state, then_state)
        } else {
            (0, then_state, else_state)
        };
        if present.position(symbol).is_none() && null_state.position(symbol).is_some() {
            self.drop_named(
                PlannerDropPoint::BranchExit { control, branch },
                symbol,
                null_state,
            );
        }
    }

    pub(super) fn drop_owned_value(
        &mut self,
        point: PlannerDropPoint,
        value: OwnedValue,
        closure: Option<ExpressionId>,
        state: &mut ValueState,
    ) {
        self.drop_owned_value_with_binding_drop(point, value, closure, state, None);
    }

    fn drop_owned_value_with_binding_drop(
        &mut self,
        point: PlannerDropPoint,
        value: OwnedValue,
        closure: Option<ExpressionId>,
        state: &mut ValueState,
        cause: Option<action_source::BindingDropCause>,
    ) {
        self.owner_loop
            .segment_drop(point.into_unit(self.checker.source_unit), value.symbol);
        let inherited = inherited_shared_site::retire(state, &value, closure);
        let mut shared_sources = Vec::new();
        if let Some(closure) = closure {
            let captures = self.checker.captures_of(closure).collect::<Vec<_>>();
            for capture in captures.into_iter().rev() {
                if capture.mode() == ClosureCaptureMode::Shared {
                    self.end_shared_capture(point, &value, capture, state);
                }
                if capture.mode() == ClosureCaptureMode::Owned
                    && capture.effect() == ClosureCaptureEffect::Move
                {
                    self.drop_capture_owner(point, value.owner.as_ref(), capture.source());
                    self.emit_owner_teardown(
                        point,
                        OwnerTeardown::Captured {
                            wrapper: closure,
                            source: capture.source(),
                        },
                        capture.reference_span(),
                        None,
                    );
                } else if capture.mode() == ClosureCaptureMode::Shared
                    && let UnitClosureCaptureSource::Symbol(source) = capture.source()
                {
                    shared_sources.push(source);
                }
            }
        }
        if let Some(choice) = &mut self.owner_choice {
            choice.dropped(point.into_unit(self.checker.source_unit), value.symbol);
        }
        if let Some(owner) = value.owner.as_ref() {
            self.owner_event(crate::ownership_checking::UnitOwnerTransportEvent::Drop {
                point: point.into_unit(self.checker.source_unit),
                symbol: value.symbol,
                owner: owner.clone(),
            });
        }
        let cause = cause.and_then(|cause| {
            self.iteration_actions
                .verify_removed_binding_owner(cause, &value)
        });
        let before = self.facts.len();
        let old_actions = self.iteration_actions.len();
        self.emit_owner_teardown(
            point,
            OwnerTeardown::Named {
                symbol: value.symbol,
                _closure: closure,
            },
            value.origin,
            cause,
        );
        if self.common_backing.tracks_holder(value.symbol) {
            let expected =
                PlannerDropFact::new(point, PlannerDropTarget::Named(value.symbol), value.origin)
                    .into_unit(self.checker.source_unit);
            let actual = self
                .iteration_actions
                .newly_recorded_drop(old_actions, point, expected)
                .map(|_| (before, expected));
            if let Some(terminal) = self.common_backing.finish(
                &value,
                point.into_unit(self.checker.source_unit),
                actual,
                state,
            ) {
                let backing = terminal.backing();
                if self.live_after(point).contains(&backing.symbol) {
                    self.common_backing.fail(terminal.assignment());
                } else {
                    let flat_ordinal = self.facts.len();
                    let old_actions = self.iteration_actions.len();
                    self.drop_named_asap(point, backing.symbol, state);
                    let expected = PlannerDropFact::new(
                        point,
                        PlannerDropTarget::Named(backing.symbol),
                        backing.origin,
                    )
                    .into_unit(self.checker.source_unit);
                    let actual = if state.position(backing.symbol).is_none() {
                        self.iteration_actions
                            .newly_recorded_drop(old_actions, point, expected)
                            .map(|_| (flat_ordinal, expected))
                    } else {
                        None
                    };
                    self.common_backing.finish_backing(terminal, actual);
                }
            }
        }
        self.observe_alias_call_drop(point, &value, before, state);
        self.drop_normal_header(point, &value, state);
        self.drop_replace_consumer(point, &value, state);
        for source in shared_sources.into_iter().chain(inherited) {
            // Match-edge liveness excludes reads in the selected entry body.
            if !matches!(point, PlannerDropPoint::WhenAlternativeMatch { .. })
                && !self.has_live_shared_capture(state, source)
                && !self.live_after(point).contains(&source)
            {
                self.drop_named_asap(point, source, state);
            }
        }
        if self
            .comma_when
            .watches_terminal(point.into_unit(self.checker.source_unit), value.symbol)
        {
            let actual_unit_call = match point {
                PlannerDropPoint::CallReturn(call) => self
                    .checker
                    .typed
                    .call(self.checker.unit_expression(call))
                    .is_some_and(|desc| {
                        desc.target() == crate::type_checking::UnitCallTarget::FunctionValue
                            && !desc.aborts()
                            && desc.receiver().is_none()
                            && desc.arguments().is_empty()
                            && desc.borrow_return().is_none()
                            && self.checker.typed.types().get(desc.return_type())
                                == Some(&crate::type_checking::UnitTypeKind::Builtin(
                                    crate::type_checking::BuiltinType::Unit,
                                ))
                    }),
                _ => false,
            };
            self.comma_when.terminal(
                point.into_unit(self.checker.source_unit),
                &value,
                before,
                &self.facts,
                actual_unit_call,
            );
        }
        self.alias_cleanup.previous_pick.terminal(
            self.checker.source_unit,
            point,
            &value,
            before,
            &self.facts,
        );
    }

    /// Emit the real teardown for an owner already removed from planner state.
    /// The caller determines liveness and orders shared-loan ends separately.
    fn emit_owner_teardown(
        &mut self,
        point: PlannerDropPoint,
        target: OwnerTeardown,
        origin: Span,
        cause: Option<action_source::BindingDropCause>,
    ) {
        let fact = target.fact(point, origin);
        if let Some(lane) = &mut self.alternative_terminal {
            lane.record(point, &target, fact.into_unit(self.checker.source_unit));
        }
        #[cfg(test)]
        let previous = self.iteration_actions.len();
        self.push_fact_with_binding_drop(fact, cause);
        #[cfg(test)]
        {
            let recorded = self.iteration_actions.newly_recorded_drop(
                previous,
                point,
                fact.into_unit(self.checker.source_unit),
            );
            match target {
                OwnerTeardown::Captured { wrapper, source } => {
                    super::selected_capture_replay::cleanup(point, wrapper, source, recorded);
                }
                OwnerTeardown::Named {
                    symbol,
                    _closure: Some(wrapper),
                } => {
                    super::selected_capture_replay::owner_cleanup(point, wrapper, symbol, recorded);
                }
                OwnerTeardown::Named { _closure: None, .. } => {}
            }
        }
    }

    // A closure can keep its source alive after the last explicit source read.
    pub(super) fn has_live_shared_capture(&self, state: &ValueState, symbol: UnitSymbolId) -> bool {
        state.closures.values().any(|&closure| {
            self.checker.captures_of(closure).any(|capture| {
                capture.mode() == ClosureCaptureMode::Shared
                    && capture.source() == UnitClosureCaptureSource::Symbol(symbol)
            })
        })
    }

    pub(super) fn push_fact(&mut self, fact: PlannerDropFact) {
        self.push_fact_with_binding_drop(fact, None);
    }

    fn push_fact_with_binding_drop(
        &mut self,
        mut fact: PlannerDropFact,
        cause: Option<action_source::BindingDropCause>,
    ) {
        // Normalize once before both the flat drop product and ordered cleanup consume it.
        if let crate::ownership_checking::UnitDropTarget::Temporary(expression) =
            fact.into_unit(self.checker.source_unit).target()
            && let Some((owner, origin)) = self
                .checker
                .constant_temporary_origin(expression.expression())
        {
            fact = PlannerDropFact::new(
                fact.point(),
                PlannerDropTarget::Temporary(owner.expression()),
                origin,
            );
        }
        if !self.facts.contains(&fact) {
            self.facts.push(fact);
            #[cfg(test)]
            self.origin_dropped(fact);
            if let Some(scope) = self.active_same_backing_scope {
                scope.drop_owner(fact.into_unit(self.checker.source_unit));
            }
            self.drop_root_old_token(fact);
            self.iteration_actions.push_with_binding_drop(
                (
                    fact.point(),
                    crate::ownership_checking::UnitIterationCleanupAction::Drop(
                        fact.into_unit(self.checker.source_unit),
                    ),
                ),
                cause,
            );
        }
    }
}
