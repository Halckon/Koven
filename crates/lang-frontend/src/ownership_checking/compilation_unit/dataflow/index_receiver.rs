//! 下标求值期间的接收者保护（Guide 12）：`h.xs[i]`、`g[0][i]` 的接收者先求值一次，
//! 之后才求值下标；下标改写该接收者后，已求值的地址不再有效。

use super::{AccessKind, ActiveLoanTarget, Checker, Flows, OwnershipCheckingError, State};
use crate::{
    ast::ExpressionId,
    diagnostic::{Diagnostic, Severity},
    name_resolution::SymbolKind,
    ownership_checking::UnitOwnershipPlace,
    parser::Expression,
    source::Span,
    type_checking::{UnitElementPlaceDescriptor, UnitExpressionId},
};

/// 正在求值下标的接收者。改写只在下标正常完成、元素真正被访问时才构成冲突，
/// 因此先记下位置：改写后随即 `return`、`break` 的路径仍然合法。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct IndexReceiver {
    owner: UnitExpressionId,
    place: UnitOwnershipPlace,
    origin: Span,
    write: Option<(AccessKind, Span)>,
}

impl State {
    /// 合流时保留任一入边上最早的改写。两侧处在同一组嵌套下标中，条目一一对应。
    pub(super) fn merge_index_receivers(&mut self, source: Vec<IndexReceiver>) {
        for incoming in source {
            let Some(held) = self
                .index_receivers
                .iter_mut()
                .find(|held| held.owner == incoming.owner)
            else {
                continue;
            };
            held.write = match (held.write, incoming.write) {
                (Some(left), Some(right)) if right.1.start() < left.1.start() => Some(right),
                (left, right) => left.or(right),
            };
        }
    }
}

impl Checker<'_> {
    /// 求值下标。局部容器 `xs[i]` 在下标完成后才取得元素地址，不需要保护；
    /// 整个根被移走由随后的元素访问报告 L0131。
    pub(super) fn check_index_with_receiver(
        &mut self,
        address: UnitElementPlaceDescriptor,
        mut flows: Flows,
    ) -> Result<Flows, OwnershipCheckingError> {
        let receiver = address.receiver().expression();
        let owner = address.expression();
        let held = match flows.next.as_mut() {
            Some(state) if self.is_projected_receiver(receiver)? => {
                match self.loan_place(receiver)? {
                    Some(place) => {
                        let place = self.canonical_borrow_place(&place, state);
                        state.index_receivers.push(IndexReceiver {
                            owner,
                            place,
                            origin: self.parsed.ast().expressions().get(receiver)?.span(),
                            write: None,
                        });
                        true
                    }
                    None => false,
                }
            }
            _ => false,
        };
        let errors = self.diagnostics.len();
        let mut flows = self.chain_expression(
            flows,
            address.index().expression(),
            super::ExpressionUse::Read,
        )?;
        if !held {
            return Ok(flows);
        }
        if self.diagnostics.len() == errors
            && let Some(state) = &flows.next
            && let Some(held) = state
                .index_receivers
                .iter()
                .find(|held| held.owner == owner)
            && let Some((access, span)) = held.write
        {
            let message = match access {
                AccessKind::Mutation => "mutation conflicts with an active loan",
                _ => "new loan conflicts with an active loan",
            };
            let mut diagnostic = Diagnostic::new(
                self.sources,
                Severity::Error,
                self.codes.loan_conflict,
                message,
                span,
            )?;
            diagnostic.add_label(self.sources, held.origin, "conflicting loan starts here")?;
            self.diagnostics.push(diagnostic);
        }
        for state in flows.states_mut() {
            state.index_receivers.retain(|held| held.owner != owner);
        }
        Ok(flows)
    }

    /// 接收者是字段、元素等投影，而不是直接写出的局部容器名。
    fn is_projected_receiver(
        &self,
        mut receiver: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        loop {
            match self.parsed.ast().expressions().get(receiver)?.payload() {
                Expression::Group { expression } => receiver = *expression,
                Expression::Name => {
                    return Ok(self.place(receiver)?.is_some_and(|place| {
                        self.symbol_kind(place.root()) == Some(SymbolKind::Field)
                    }));
                }
                _ => return Ok(true),
            }
        }
    }

    /// 登记一次已获准的改写或独占借用。
    pub(super) fn note_index_receiver_write(
        &self,
        target: &ActiveLoanTarget,
        access: AccessKind,
        span: Span,
        state: &mut State,
    ) {
        if !matches!(access, AccessKind::Mutation | AccessKind::ExclusiveLoan) {
            return;
        }
        for held in &mut state.index_receivers {
            let overlaps = match target {
                ActiveLoanTarget::Place(place) => held.place.overlaps(place),
                ActiveLoanTarget::This => {
                    self.symbol_kind(held.place.root()) == Some(SymbolKind::Field)
                }
            };
            if overlaps && held.write.is_none() {
                held.write = Some((access, span));
            }
        }
    }
}
