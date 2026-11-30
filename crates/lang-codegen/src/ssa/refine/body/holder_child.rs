//! Physical slot pairs only. The caller must prove which child a holder owns.
use super::{EntityType, FunctionId, LoanKind, ROp, RStmt, RefinedBody, Slot, SsaTypeId};

#[derive(Clone, Copy)]
pub(in crate::ssa::refine) struct HolderChild {
    holder: Slot,
    child: Slot,
}

impl HolderChild {
    pub(in crate::ssa::refine) const fn new(holder: Slot, child: Slot) -> Self {
        Self { holder, child }
    }

    pub(in crate::ssa::refine) const fn slots(self) -> [Slot; 2] {
        [self.holder, self.child]
    }

    /// Authenticate the actual, direct singleton Shared capture produced by
    /// ordinary callable formation, with the already-checked source ABI.
    pub(in crate::ssa::refine) fn from_direct_formation(
        statements: &[RStmt],
        root_owner: Slot,
        holder: Slot,
        expected: (SsaTypeId, FunctionId),
    ) -> Option<Self> {
        let [root, begin, construct] = statements else {
            return None;
        };
        let ([place], [child]) = (root.results.as_slice(), begin.results.as_slice()) else {
            return None;
        };
        (matches!(root.op, ROp::RootPlace { owner } if owner == root_owner)
            && matches!(begin.op, ROp::BorrowBegin { place: at, kind: LoanKind::Shared } if at == *place)
            && matches!(&construct.op, ROp::ClosureConstruct { closure, thunk, captures }
                if (*closure, *thunk) == expected && captures == &[*child])
            && construct.results == [holder])
            .then_some(Self::new(holder, *child))
    }

    fn types(self, body: &RefinedBody) -> Option<[EntityType; 2]> {
        let holder = *body.slots.get(self.holder.0)?;
        let child = *body.slots.get(self.child.0)?;
        match (holder, child) {
            (
                EntityType::Value(_),
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    ..
                },
            ) => Some([holder, child]),
            _ => None,
        }
    }

    pub(in crate::ssa::refine) fn reserve_like(self, body: &mut RefinedBody) -> Option<Self> {
        let [holder, child] = self.types(body)?.map(|ty| body.slot(ty));
        Some(Self::new(holder, child))
    }

    /// Alias inputs, in order, to a previously reserved header pair.
    /// Matching types do not establish physical holder/child correspondence.
    pub(in crate::ssa::refine) fn aliases_to(
        self,
        target: Self,
        body: &RefinedBody,
    ) -> Option<[(Slot, Slot); 2]> {
        (self.types(body)? == target.types(body)?)
            .then_some([(self.holder, target.holder), (self.child, target.child)])
    }
}
