//! 条件消费 `own this` 后的合流：仍持有接收者的前驱在进入合流块之前释放它。
use super::*;

impl Builder<'_, '_> {
    /// 前端合流只记录“接收者不再可用”，不给仍持有它的路径发布析构点。CFG 建完后按边补齐，
    /// `if`、`when`、短路和循环退出共用这一条规则。
    pub(super) fn settle_receiver_joins(&mut self) -> Result<(), LoweringError> {
        let (Some(receiver), Some(owner)) = (self.inputs.receiver, self.receiver) else {
            return Ok(());
        };
        if receiver.mode != ParameterMode::Value || !self.move_only(receiver.ty) {
            return Ok(());
        }
        for index in 0..self.body.blocks.len() {
            let from = BlockRef(index);
            if self.exit_this_dead.contains(&from) {
                continue;
            }
            let Some((terminator, span)) = self.body.blocks[index].terminator.clone() else {
                continue;
            };
            let successors = terminator.successors();
            let consumed = |block: &BlockRef| self.entry_this_dead.contains(block);
            if !successors.iter().any(consumed) {
                continue;
            }
            // 资源的析构时机可观察，必须等到词法退出；没有退出点事实时明确拒绝。
            if self.receiver_is_resource(receiver.ty) {
                return Err(error(LoweringErrorKind::UnsupportedNode, span));
            }
            if successors.iter().all(consumed) {
                self.drop_receiver_at(from, owner, span);
                continue;
            }
            // 只有一条出边进入已消费的合流块，拆出这条边，另一条边继续持有接收者。
            let RTerm::Branch {
                condition,
                mut when_true,
                mut when_false,
            } = terminator
            else {
                return Err(error(LoweringErrorKind::UnsupportedNode, span));
            };
            let target = if self.entry_this_dead.contains(&when_true) {
                &mut when_true
            } else {
                &mut when_false
            };
            let edge = self.body.block();
            let join = std::mem::replace(target, edge);
            self.body.blocks[edge.0].has_predecessor = true;
            self.body.blocks[edge.0].origin = Some(span);
            self.body.blocks[edge.0].terminator = Some((RTerm::Goto(join), span));
            self.drop_receiver_at(edge, owner, span);
            self.body.blocks[index].terminator = Some((
                RTerm::Branch {
                    condition,
                    when_true,
                    when_false,
                },
                span,
            ));
        }
        Ok(())
    }

    fn drop_receiver_at(&mut self, block: BlockRef, owner: Slot, span: Span) {
        self.body.blocks[block.0]
            .statements
            .push(crate::ssa::refine::body::RStmt {
                loop_tag: None,
                fresh_loop_tag: None,
                loan_tag: None,
                op: ROp::Drop { owner },
                results: Vec::new(),
                span,
            });
    }

    /// 类型本身无法证明时（例如 closure 字段），只有程序完全没有 `deinit` 才算非资源。
    fn receiver_is_resource(&self, ty: UnitTypeId) -> bool {
        self.inputs.typed.is_resource_type(ty).unwrap_or_else(|| {
            self.inputs
                .typed
                .signatures()
                .declarations()
                .iter()
                .filter_map(|declaration| declaration.nominal())
                .any(|nominal| nominal.has_deinit())
        })
    }
}
