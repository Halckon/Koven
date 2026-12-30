//! SPEC-1336：`for (x in w)` 中的 `return`，`w` 是 `borrow val` 绑定。
use super::*;
use crate::ssa::refine::build::borrow_binding::BindingEnd;

impl Builder<'_, '_> {
    /// 结束 `return` 时终止的借用绑定，返回须推迟的部分及其归还位置（迭代清理动作的下标）。
    ///
    /// 迭代来源借自绑定本身，须先归还元素与来源借用，绑定才能结束；其后发布的绑定可能是
    /// 它的父视图，一并推迟以保持发布顺序。其余绑定维持原有时机。
    pub(in crate::ssa::refine::build) fn end_return_bindings(
        &mut self,
        point: UnitDropPoint,
    ) -> Result<Vec<(usize, BindingEnd)>, LoweringError> {
        let mut ends = self.result_binding_ends(point);
        let actions = self.inputs.owned.iteration_cleanup_at(point);
        let mut release = 0;
        let mut deferred = Vec::new();
        for end in &ends {
            release = self
                .loops
                .iter()
                .filter(|frame| self.iterates_binding(frame, end.binding()))
                .filter_map(|frame| {
                    actions?.iter().position(
                        |action| matches!(action, Action::EndSource(id) if *id == frame.statement),
                    )
                })
                .map(|position| position + 1)
                .fold(release, usize::max);
            if release > 0 {
                deferred.push((release, *end));
            }
        }
        ends.truncate(ends.len() - deferred.len());
        self.end_binding_facts(point, ends)?;
        Ok(deferred)
    }

    /// 按发布顺序执行迭代清理，并在各自位置归还推迟的绑定；根 owner 的析构排在其后。
    pub(in crate::ssa::refine::build) fn binding_iteration_cleanup(
        &mut self,
        point: UnitDropPoint,
        deferred: Vec<(usize, BindingEnd)>,
    ) -> Result<(), LoweringError> {
        let mut actions = self
            .inputs
            .owned
            .iteration_cleanup_at(point)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, self.inputs.span))?
            .to_vec();
        let mut done = 0;
        for (release, end) in deferred {
            let rest = actions.split_off(release - done);
            self.emit_iteration_cleanup_actions(point, actions)?;
            self.end_binding_facts(point, vec![end])?;
            actions = rest;
            done = release;
        }
        self.emit_iteration_cleanup_actions(point, actions)
    }

    fn iterates_binding(
        &self,
        frame: &LoopFrame,
        binding: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        frame.seq_for.is_some()
            && self
                .inputs
                .ordinary_iteration(frame.statement)
                .is_some_and(|plan| {
                    matches!(plan.source(), Some(UnitLoanTarget::Place(place))
                        if place.is_root() && place.root() == binding)
                })
    }
}
