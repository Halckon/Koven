//! Physical materialization only. The caller proves that these are the complete
//! continuing predecessors, verifies the actual take and selects the lexical drop.
//! This layer neither authenticates a call nor infers custody from a missing slot.
use super::{
    BlockRef, EntityType, LoweringError, LoweringErrorKind, Ownership, ROp, RTerm, Slot, Span,
    SsaTypeId, SsaTypeKind, error,
};
use crate::ssa::refine::body::{RStmt, RefinedBody};

pub(in crate::ssa::refine::build) struct OwnerPredecessors {
    pub(in crate::ssa::refine::build) consumed: BlockRef,
    pub(in crate::ssa::refine::build) retained: BlockRef,
}

impl OwnerPredecessors {
    /// Both assignments must be valid before allocating any slot or mutating either edge.
    pub(in crate::ssa::refine::build) fn materialize(
        self,
        body: &mut RefinedBody,
        types: &[SsaTypeKind],
        owner: Slot,
        nullable: SsaTypeId,
        join: BlockRef,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let Some(&EntityType::Value(inner)) = body.slots.get(owner.0) else {
            return Err(invalid());
        };
        let represented = match (types.get(inner.index()), types.get(nullable.index())) {
            (
                Some(SsaTypeKind::HeapOwner { .. }),
                Some(SsaTypeKind::NullableHandle { inner: actual }),
            )
            | (
                Some(SsaTypeKind::Aggregate {
                    ownership: Ownership::MoveOnly,
                    ..
                }),
                Some(SsaTypeKind::InlineNullable { inner: actual, .. }),
            )
            | (
                Some(SsaTypeKind::TaggedUnion {
                    ownership: Ownership::MoveOnly,
                    ..
                }),
                Some(SsaTypeKind::InlineNullable {
                    inner: actual,
                    niche: false,
                }),
            ) => *actual == inner,
            _ => false,
        };
        if !represented
            || inner.module() != nullable.module()
            || self.consumed == self.retained
            || body.blocks.get(join.0).is_none()
        {
            return Err(invalid());
        }
        for block in [self.consumed, self.retained] {
            let edge = body.blocks.get(block.0).ok_or_else(invalid)?;
            if block == join
                || !matches!(&edge.terminator, Some((RTerm::Goto(target), _)) if *target == join)
            {
                return Err(invalid());
            }
        }
        let slot = body.slot(EntityType::Value(nullable));
        body.assign_partial_resource_edge(
            self.consumed,
            ROp::NullableNull { nullable },
            slot,
            span,
        );
        body.assign_partial_resource_edge(
            self.retained,
            ROp::NullableWrap { nullable, owner },
            slot,
            span,
        );
        Ok(slot)
    }
}

impl RefinedBody {
    pub(super) fn assign_partial_resource_edge(
        &mut self,
        block: BlockRef,
        op: ROp,
        slot: Slot,
        span: Span,
    ) {
        self.blocks[block.0].statements.push(RStmt {
            loop_tag: None,
            fresh_loop_tag: None,
            loan_tag: None,
            op,
            results: vec![slot],
            span,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssa::model::Program;
    use lang_frontend::source::SourceMap;

    #[test]
    fn optional_owner_join_uses_actual_blocks_and_rejects_invalid_edges_atomically() {
        let mut sources = SourceMap::new();
        let source = sources.add_source("join.ko", "when").unwrap();
        let span = sources.span(source, 0, 4).unwrap();
        let mut program = Program::default();
        let id = program.add_module("join");
        let foreign = program.add_module("foreign");
        let module = program.module_mut(id).unwrap();
        let text = module.add_string_owner_type();
        let payload = module.add_aggregate_type("Live", vec![text]).unwrap();
        let empty = module.add_aggregate_type("Quit", vec![]).unwrap();
        let msg = module
            .add_tagged_union_type("Msg", vec![payload, empty])
            .unwrap();
        let nullable = module.add_inline_nullable_type(msg).unwrap();
        let wrong = module.add_inline_nullable_type(payload).unwrap();
        let mut body = RefinedBody::default();
        let owner = body.slot(EntityType::Value(msg));
        let retained = body.block();
        let join = body.block();
        let diverged = body.block();
        let consumed = body.block();
        body.blocks[retained.0].terminator = Some((RTerm::Goto(join), span));
        body.blocks[consumed.0].terminator = Some((RTerm::Goto(join), span));
        body.blocks[diverged.0].terminator = Some((RTerm::Return(None), span));
        let foreign_type = SsaTypeId {
            module: foreign,
            index: nullable.index(),
        };
        for (absent, live, target, ty) in [
            (consumed, consumed, join, nullable),
            (consumed, diverged, join, nullable),
            (diverged, retained, join, nullable),
            (consumed, retained, diverged, nullable),
            (consumed, retained, join, wrong),
            (consumed, retained, join, foreign_type),
        ] {
            let edges = OwnerPredecessors {
                consumed: absent,
                retained: live,
            };
            assert!(
                edges
                    .materialize(&mut body, &module.types, owner, ty, target, span)
                    .is_err()
            );
            assert_eq!(body.slots.len(), 1);
            assert!(body.blocks.iter().all(|block| block.statements.is_empty()));
        }
        let slot = OwnerPredecessors { consumed, retained }
            .materialize(&mut body, &module.types, owner, nullable, join, span)
            .unwrap();
        assert_eq!(
            body.slots,
            [EntityType::Value(msg), EntityType::Value(nullable)]
        );
        assert!(
            matches!(body.blocks[consumed.0].statements.as_slice(), [RStmt {
            op: ROp::NullableNull { nullable: ty }, results, ..
        }] if *ty == nullable && results.as_slice() == [slot])
        );
        assert!(
            matches!(body.blocks[retained.0].statements.as_slice(), [RStmt {
            op: ROp::NullableWrap { nullable: ty, owner: source }, results, ..
        }] if *ty == nullable && *source == owner && results.as_slice() == [slot])
        );
        assert!(body.blocks[diverged.0].statements.is_empty());
        assert!(body.blocks[join.0].statements.is_empty());
    }
}
