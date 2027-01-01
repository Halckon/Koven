//! Do not repurpose null assertion lowering: a returning null edge must clean up.
use super::*;
use lang_frontend::name_resolution::UnitSymbolId;
use std::collections::{BTreeMap, BTreeSet};

impl Builder<'_, '_> {
    pub(super) fn copyable_elvis_join(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        payload: UnitTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let Some(owner) = self.required(left)? else {
            return Ok(Lowered::Diverged);
        };
        let inner = self.ssa_type(payload, span)?;
        let EntityType::Value(wrapper) = self.body.slots[owner.0] else {
            return Err(invalid());
        };
        let inline = matches!(
            self.types.ssa_types.get(wrapper.index()),
            Some(crate::ssa::model::SsaTypeKind::InlineNullable { inner: actual, .. }) if *actual == inner
        );
        if !inline && self.types.map_results.get(&wrapper) != Some(&inner) {
            return Err(invalid());
        }

        let absent = self.body.block();
        let present = self.body.block();
        let join = self.body.block();
        let ty = EntityType::Value(inner);
        let result = self.body.slot(ty);
        let proof = self.body.slot(EntityType::Loan {
            kind: crate::ssa::model::LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;

        let control = self.unit(expression);
        let unit = self.is_unit(payload);
        let entry = JoinViews::capture(self);
        let temporaries = self.temporaries.clone();
        self.enter(present);
        let payload = self.value(ROp::NullableTake { owner, proof }, ty, span)?;
        self.push(ROp::Alias { source: payload }, vec![result], span)?;
        self.drops(UnitDropPoint::BranchExit { control, branch: 0 })?;
        self.goto(join, span)?;

        entry.restore(self);
        self.temporaries = temporaries;
        self.enter(absent);
        let fallback = if unit {
            self.required_unit(right)?
        } else {
            self.required(right)?
        }
        .ok_or_else(invalid)?;
        self.push(ROp::Alias { source: fallback }, vec![result], span)?;
        self.drops(UnitDropPoint::BranchExit { control, branch: 1 })?;
        entry.end_new(self, span)?;
        self.goto(join, span)?;

        self.enter(join);
        // 零大小结果只参与控制流，不产生需要交付的槽位。
        Ok(if unit {
            Lowered::Unit
        } else {
            Lowered::Value(result)
        })
    }

    pub(super) fn returning_scalar_elvis(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        payload: UnitTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let owner = self.required(left)?.ok_or_else(invalid)?;
        let inner = self.ssa_type(payload, span)?;
        let EntityType::Value(wrapper) = self.body.slots[owner.0] else {
            return Err(invalid());
        };
        let inline = matches!(
            self.types.ssa_types.get(wrapper.index()),
            Some(crate::ssa::model::SsaTypeKind::InlineNullable { inner: actual, .. }) if *actual == inner
        );
        if !inline && self.types.map_results.get(&wrapper) != Some(&inner) {
            return Err(invalid());
        }

        let null = self.body.block();
        let present = self.body.block();
        let proof = self.body.slot(EntityType::Loan {
            kind: crate::ssa::model::LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: null,
                when_non_null: present,
            },
            span,
        )?;

        // A return emits control-transfer cleanup from the existing loop frame.
        // Those drops and loan ends belong only to the null successor.
        let views = self.active_views.clone();
        let call_loans = self.pending_call_loans.clone();
        let ranges = self.short_ranges.clone();
        let temporaries = self.temporaries.clone();
        self.block = Some(null);
        self.lower_exiting_index_arm(span, |builder| builder.expression(right))?;
        self.active_views = views;
        self.pending_call_loans = call_loans;
        self.short_ranges = ranges;
        self.temporaries = temporaries;

        self.block = Some(present);
        let value = self.value(
            ROp::NullableTake { owner, proof },
            EntityType::Value(inner),
            span,
        )?;
        // 右侧必定离开，继续执行即证明左侧变量非空，后续读取沿用该载荷。
        let root = self.ungrouped_expr(left)?;
        if let (Expression::Name, name) = self.node(root)?
            && let Ok(symbol) = self.reference(name)
        {
            self.record_narrowing(symbol, value, span)?;
        }
        self.drops(UnitDropPoint::BranchExit {
            control: self.unit(expression),
            branch: 0,
        })?;
        Ok(Lowered::Value(value))
    }

    pub(super) fn returning_owned_elvis(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let reject = || error(LoweringErrorKind::MissingFact, span);
        if let Some((symbol, payload)) =
            crate::ssa::refine::elvis::named_owner_exit(self.inputs, expression, left, right)
        {
            return self.taking_from_slot(symbol, span, |this| {
                this.named_owner_exit_elvis(expression, left, right, symbol, payload, span)
            });
        }
        let (source, payload, retire_empty) =
            crate::ssa::refine::elvis::returning_call_operand(self.inputs, expression, left, right)
                .ok_or_else(reject)?;
        let owner = self.required(left)?.ok_or_else(reject)?;
        let id = self.unit(source);
        if self.temporaries.get(&id) != Some(&owner) {
            return Err(reject());
        }

        let inner = self.ssa_type(payload, span)?;
        if retire_empty {
            let EntityType::Value(wrapper) = self.body.slots[owner.0] else {
                return Err(reject());
            };
            let valid_wrapper = matches!(
                self.types.ssa_types.get(wrapper.index()),
                Some(
                    crate::ssa::model::SsaTypeKind::NullableHandle { inner: actual }
                        | crate::ssa::model::SsaTypeKind::InlineNullable { inner: actual, .. }
                ) if *actual == inner
            ) || self.types.nullable_maps.get(&wrapper) == Some(&inner)
                // 同程序任一处实例化 Map 查询后，同型可空值统一采用 MapResult 表示。
                || self.types.map_results.get(&wrapper) == Some(&inner);
            if !valid_wrapper {
                return Err(reject());
            }
        }
        let null = self.body.block();
        let present = self.body.block();
        let proof = self.body.slot(EntityType::Loan {
            kind: crate::ssa::model::LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: null,
                when_non_null: present,
            },
            span,
        )?;

        let views = self.active_views.clone();
        let call_loans = self.pending_call_loans.clone();
        let ranges = self.short_ranges.clone();
        let remaining = self.temporaries.clone();
        self.block = Some(null);
        if retire_empty {
            // The current edge proves there is no payload to destroy.
            self.push(ROp::Drop { owner }, Vec::new(), span)?;
            self.temporaries.retain(|_, slot| *slot != owner);
        }
        self.lower_exiting_index_arm(span, |builder| builder.expression(right))?;

        self.active_views = views;
        self.pending_call_loans = call_loans;
        self.short_ranges = ranges;
        self.temporaries = remaining;
        self.block = Some(present);
        let value = self.value(
            ROp::NullableTake { owner, proof },
            EntityType::Value(inner),
            span,
        )?;
        self.deliver(left);
        self.drops(UnitDropPoint::BranchExit {
            control: self.unit(expression),
            branch: 0,
        })?;
        Ok(Lowered::Value(value))
    }
}

impl Builder<'_, '_> {
    /// SPEC-1384：空边带着空包装离开；非空边移出载荷，左侧变量随之搬空。
    fn named_owner_exit_elvis(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        symbol: UnitSymbolId,
        payload: UnitTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let owner = self.required(left)?.ok_or_else(invalid)?;
        if self.bindings.get(&symbol) != Some(&owner) {
            return Err(invalid());
        }
        let inner = self.ssa_type(payload, span)?;
        let null = self.body.block();
        let present = self.body.block();
        let proof = self.body.slot(EntityType::Loan {
            kind: crate::ssa::model::LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: null,
                when_non_null: present,
            },
            span,
        )?;

        // 右侧的离开清理只属于空边，非空边从分流前的状态继续。
        let views = self.active_views.clone();
        let call_loans = self.pending_call_loans.clone();
        let ranges = self.short_ranges.clone();
        let temporaries = self.temporaries.clone();
        self.enter(null);
        self.lower_exiting_index_arm(span, |builder| builder.expression(right))?;
        self.active_views = views;
        self.pending_call_loans = call_loans;
        self.short_ranges = ranges;
        self.temporaries = temporaries;

        self.enter(present);
        self.sync_dead();
        let value = self.take_nullable_owner(symbol, owner, proof, inner, span)?;
        self.drops(UnitDropPoint::BranchExit {
            control: self.unit(expression),
            branch: 0,
        })?;
        Ok(Lowered::Value(value))
    }
}

impl Builder<'_, '_> {
    pub(super) fn named_owned_elvis_join(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        symbol: UnitSymbolId,
        payload: UnitTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        self.taking_from_slot(symbol, span, |this| {
            this.join_named_owner(expression, left, right, symbol, payload, span)
        })
    }

    fn join_named_owner(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        symbol: UnitSymbolId,
        payload: UnitTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        // SPEC-0920: views of other bindings (for example an earlier early-return
        // narrowing) may stay active across the join, but none may involve the operand.
        // SPEC-0964: both edges must leave the same views active (see `JoinViews`).
        let entry = JoinViews::capture(self);
        if entry.views.iter().any(|view| view.symbol == symbol)
            || !self.pending_views.is_empty()
            || !self.short_ranges.is_empty()
            || !self.index_receiver_loans.is_empty()
        {
            return Err(invalid());
        }
        // 先前操作数的临时值仍等待外层表达式结束，两条边都不得改动。
        let outer_temporaries = self.temporaries.clone();
        let owner = self.required(left)?.ok_or_else(invalid)?;
        if self.bindings.get(&symbol) != Some(&owner) || self.temporaries != outer_temporaries {
            return Err(invalid());
        }
        let inner = self.ssa_type(payload, span)?;
        let ty = EntityType::Value(inner);
        let absent = self.body.block();
        let present = self.body.block();
        let join = self.body.block();
        let result = self.body.slot(ty);
        let proof = self.body.slot(EntityType::Loan {
            kind: crate::ssa::model::LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;
        let control = self.unit(expression);
        let outer = self.bindings.clone();
        // The null edge keeps the original wrapper available to RHS calls.
        self.enter(absent);
        let fallback = self.required(right)?.ok_or_else(invalid)?;
        self.deliver(right);
        self.push(ROp::Alias { source: fallback }, vec![result], span)?;
        self.drops(UnitDropPoint::BranchExit { control, branch: 1 })?;
        self.sync_dead();
        // 前端只为纯内存载荷安排空边析构；其余情形由本边释放已证明为空的包装。
        if self.dead.insert(symbol) {
            self.end_views_of(symbol, span)?;
            self.push(ROp::Drop { owner }, Vec::new(), span)?;
        }
        if self.temporaries != outer_temporaries
            || !self.pending_views.is_empty()
            || self.pending_call_loans != entry.call_loans
            || !self.short_ranges.is_empty()
            || !self.index_receiver_loans.is_empty()
        {
            return Err(invalid());
        }
        entry.end_new(self, span)?;
        let absent_exit = JoinViews::capture(self);
        let absent_dead = self.dead.clone();
        self.goto(join, span)?;
        entry.restore(self);
        self.enter(present);
        self.sync_dead();
        let available = self.value(ROp::NullableTake { owner, proof }, ty, span)?;
        self.dead.insert(symbol);
        self.push(ROp::Alias { source: available }, vec![result], span)?;
        self.drops(UnitDropPoint::BranchExit { control, branch: 0 })?;
        absent_exit.end_new(self, span)?;
        if !absent_exit.matches(self) {
            return Err(invalid());
        }
        self.require_same_owners(&outer, &absent_dead, span)?;
        self.goto(join, span)?;
        self.enter(join);
        Ok(Lowered::Value(result))
    }
}

impl Builder<'_, '_> {
    /// SPEC-0921: joins an owned nullable call temporary with its fallback. The null
    /// edge retires the empty wrapper before evaluating the fallback; the present edge
    /// takes the payload out of the temporary and delivers it as the Elvis result.
    pub(super) fn owned_call_temporary_elvis_join(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        source: ExpressionId,
        payload: UnitTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let entry = JoinViews::capture(self);
        if !self.pending_views.is_empty()
            || !self.short_ranges.is_empty()
            || !self.index_receiver_loans.is_empty()
        {
            return Err(invalid());
        }
        // Earlier operands (such as an earlier string interpolation segment) may
        // still own temporaries waiting for the enclosing expression's drop point.
        let outer_temporaries = std::mem::take(&mut self.temporaries);
        let owner = self.required(left)?.ok_or_else(invalid)?;
        // Grouping parentheses register the same owner under each group node.
        let aliases = self.temporaries.clone();
        if aliases.get(&self.unit(source)) != Some(&owner)
            || aliases.values().any(|slot| *slot != owner)
        {
            return Err(invalid());
        }
        let inner = self.ssa_type(payload, span)?;
        let ty = EntityType::Value(inner);
        let absent = self.body.block();
        let present = self.body.block();
        let join = self.body.block();
        let result = self.body.slot(ty);
        let proof = self.body.slot(EntityType::Loan {
            kind: crate::ssa::model::LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;
        let control = self.unit(expression);
        let outer = self.bindings.clone();
        self.enter(absent);
        // This edge proves the wrapper holds no payload to destroy.
        self.push(ROp::Drop { owner }, Vec::new(), span)?;
        // 右侧里的 `?` 或跳转离开整个外层表达式，出口要析构先前操作数的临时值。
        self.temporaries.clone_from(&outer_temporaries);
        let fallback = self.required(right)?.ok_or_else(invalid)?;
        self.deliver(right);
        self.push(ROp::Alias { source: fallback }, vec![result], span)?;
        self.drops(UnitDropPoint::BranchExit { control, branch: 1 })?;
        if self.temporaries != outer_temporaries
            || !self.pending_views.is_empty()
            || self.pending_call_loans != entry.call_loans
            || !self.short_ranges.is_empty()
            || !self.index_receiver_loans.is_empty()
        {
            return Err(invalid());
        }
        entry.end_new(self, span)?;
        let absent_exit = JoinViews::capture(self);
        self.sync_dead();
        let absent_dead = self.dead.clone();
        self.goto(join, span)?;
        entry.restore(self);
        self.enter(present);
        self.temporaries = aliases;
        let available = self.value(ROp::NullableTake { owner, proof }, ty, span)?;
        self.deliver(left);
        if !self.temporaries.is_empty() {
            return Err(invalid());
        }
        self.push(ROp::Alias { source: available }, vec![result], span)?;
        self.drops(UnitDropPoint::BranchExit { control, branch: 0 })?;
        absent_exit.end_new(self, span)?;
        if !absent_exit.matches(self) {
            return Err(invalid());
        }
        self.require_same_owners(&outer, &absent_dead, span)?;
        self.goto(join, span)?;
        self.enter(join);
        self.temporaries = outer_temporaries;
        Ok(Lowered::Value(result))
    }

    /// 收窄 case 载荷的汇合（SPEC-1592），其余交给返回式 owned Elvis。
    pub(super) fn owned_or_case_payload_elvis(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if let Some((_, payload)) =
            crate::ssa::refine::elvis::case_payload_join(self.inputs, expression, left, right)
        {
            return self.case_payload_elvis_join(expression, left, right, payload, span);
        }
        if let Some((_, payload)) =
            crate::ssa::refine::elvis::case_payload_exit(self.inputs, expression, left, right)
        {
            return self.case_payload_elvis_exit(expression, left, right, payload, span);
        }
        self.returning_owned_elvis(expression, left, right, span)
    }

    fn case_payload_elvis_exit(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        payload: UnitTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let Some(owner) = self.required(left)? else {
            return Ok(Lowered::Diverged);
        };
        let inner = self.ssa_type(payload, span)?;
        let null = self.body.block();
        let present = self.body.block();
        let proof = self.body.slot(EntityType::Loan {
            kind: crate::ssa::model::LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: null,
                when_non_null: present,
            },
            span,
        )?;

        let views = self.active_views.clone();
        let call_loans = self.pending_call_loans.clone();
        let ranges = self.short_ranges.clone();
        let temporaries = self.temporaries.clone();
        self.enter(null);
        // 空边上已证明包装内无载荷，先释放空包装再执行发散分支。
        self.push(ROp::Drop { owner }, Vec::new(), span)?;
        self.lower_exiting_index_arm(span, |builder| builder.expression(right))?;

        self.active_views = views;
        self.pending_call_loans = call_loans;
        self.short_ranges = ranges;
        self.temporaries = temporaries;
        self.enter(present);
        let value = self.value(
            ROp::NullableTake { owner, proof },
            EntityType::Value(inner),
            span,
        )?;
        self.drops(UnitDropPoint::BranchExit {
            control: self.unit(expression),
            branch: 0,
        })?;
        Ok(Lowered::Value(value))
    }

    /// 左侧是收窄 case 的 MoveOnly 载荷：求值左侧已整体消费 subject，载荷成为本 Elvis 独占的
    /// 可空值，前端不为它规划清理。空边先释放已证明为空的包装，非空边移出内层作为结果。
    pub(super) fn case_payload_elvis_join(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        payload: UnitTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let entry = JoinViews::capture(self);
        if !self.pending_views.is_empty()
            || !self.short_ranges.is_empty()
            || !self.index_receiver_loans.is_empty()
        {
            return Err(invalid());
        }
        let outer_temporaries = self.temporaries.clone();
        let Some(owner) = self.required(left)? else {
            return Ok(Lowered::Diverged);
        };
        if self.temporaries != outer_temporaries {
            return Err(invalid());
        }
        let inner = self.ssa_type(payload, span)?;
        let ty = EntityType::Value(inner);
        let absent = self.body.block();
        let present = self.body.block();
        let join = self.body.block();
        let result = self.body.slot(ty);
        let proof = self.body.slot(EntityType::Loan {
            kind: crate::ssa::model::LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;
        let control = self.unit(expression);
        let outer = self.bindings.clone();
        self.enter(absent);
        self.push(ROp::Drop { owner }, Vec::new(), span)?;
        let fallback = self.required(right)?.ok_or_else(invalid)?;
        self.deliver(right);
        self.push(ROp::Alias { source: fallback }, vec![result], span)?;
        self.drops(UnitDropPoint::BranchExit { control, branch: 1 })?;
        if self.temporaries != outer_temporaries
            || !self.pending_views.is_empty()
            || self.pending_call_loans != entry.call_loans
            || !self.short_ranges.is_empty()
            || !self.index_receiver_loans.is_empty()
        {
            return Err(invalid());
        }
        entry.end_new(self, span)?;
        let absent_exit = JoinViews::capture(self);
        self.sync_dead();
        let absent_dead = self.dead.clone();
        self.goto(join, span)?;
        entry.restore(self);
        self.enter(present);
        let available = self.value(ROp::NullableTake { owner, proof }, ty, span)?;
        self.push(ROp::Alias { source: available }, vec![result], span)?;
        self.drops(UnitDropPoint::BranchExit { control, branch: 0 })?;
        absent_exit.end_new(self, span)?;
        if !absent_exit.matches(self) {
            return Err(invalid());
        }
        self.require_same_owners(&outer, &absent_dead, span)?;
        self.goto(join, span)?;
        self.enter(join);
        Ok(Lowered::Value(result))
    }

    /// 右侧移走的外层绑定须在另一条边上也已析构。frontend 不为资源类型登记该析构，此时按未实现
    /// 拒绝，否则跳过右侧的路径会泄漏它。
    fn require_same_owners(
        &mut self,
        outer: &BTreeMap<UnitSymbolId, Slot>,
        absent_dead: &BTreeSet<UnitSymbolId>,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.sync_dead();
        if absent_dead
            .symmetric_difference(&self.dead)
            .any(|symbol| outer.contains_key(symbol))
        {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        Ok(())
    }
}

/// SPEC-0964: the views active on one owned Elvis edge and the loans of earlier call
/// arguments. The null edge may end a narrowed view
/// inside the fallback (its binding's last use) when the frontend ends the same binding
/// on the present edge's branch exit, so the join compares the two exits with each
/// other rather than with the entry state. Pending argument loans (an Elvis passed as a
/// later call argument) stay untouched on both edges.
struct JoinViews {
    views: Vec<View>,
    call_loans: Vec<Slot>,
}

impl JoinViews {
    fn capture(builder: &Builder<'_, '_>) -> Self {
        Self {
            views: builder.active_views.clone(),
            call_loans: builder.pending_call_loans.clone(),
        }
    }

    /// Rewinds to the entry state before lowering the second edge.
    fn restore(&self, builder: &mut Builder<'_, '_>) {
        builder.active_views.clone_from(&self.views);
        builder.pending_call_loans.clone_from(&self.call_loans);
    }

    /// Ends the views this edge holds beyond the captured ones: views the fallback obtained
    /// for itself, or outer views the fallback consumed by mutating their owner.
    fn end_new(&self, builder: &mut Builder<'_, '_>, span: Span) -> Result<(), LoweringError> {
        builder.end_new_views(&self.views, span)
    }

    /// Both edges reach the join with the same active views.
    fn matches(&self, builder: &Builder<'_, '_>) -> bool {
        builder.active_views.len() == self.views.len()
            && builder
                .active_views
                .iter()
                .zip(&self.views)
                .all(|(left, right)| left.symbol == right.symbol && left.slot == right.slot)
            && builder.pending_call_loans == self.call_loans
    }
}
