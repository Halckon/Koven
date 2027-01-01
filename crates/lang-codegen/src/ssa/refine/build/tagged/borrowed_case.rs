//! 借用的 MoveOnly 枚举：读取判别值，并按已证明的 case 借出载荷（SPEC-1395）。
use lang_frontend::source::Span;

use super::super::Builder;
use crate::ssa::{
    lowering_support::LoweringError,
    refine::{
        body::{RAbort, RTerm, Slot},
        borrowed_box::CaseField,
    },
};

impl Builder<'_, '_> {
    /// 载荷借用；第二项按建立次序列出须由调用方在用完后逆序归还的借用。`when` 分支内复用该分支的载荷借用。
    /// `is` 收窄没有分支级借用：SSA 只承认紧邻判别测试真边上的载荷，因此就地再测一次，
    /// 已由前端证明不可达的失败边直接中止。
    pub(in crate::ssa::refine::build) fn borrowed_case_loan(
        &mut self,
        field: CaseField,
        span: Span,
    ) -> Result<(Slot, Vec<Slot>), LoweringError> {
        let active = self.borrowed_cases.iter().rev().find_map(|(case, loan)| {
            (*case == field.case && self.active_views.iter().any(|view| view.slot == *loan))
                .then_some(*loan)
        });
        if let Some(loan) = active {
            return Ok((loan, Vec::new()));
        }
        let case = field.case;
        let (owner, mut cleanup) = match self.borrowed_enum_loan(case.root, case.symbol, span) {
            Ok((owner, view)) => (owner, view.into_iter().collect::<Vec<_>>()),
            Err(_) => {
                // `when (e: E?)` 的 `nullable_move_enum_when_subject` 会快照标签并立即结束非空借用视图；
                // 在 `is E.A -> e.x` 分支内按前端已证明的非空性就地重新判空并取得共享借用。
                let Some((proof, extra)) =
                    self.nullable_enum_proof(case.root, case.symbol, span)?
                else {
                    return Err(crate::ssa::lowering_support::error(
                        crate::ssa::lowering_support::LoweringErrorKind::MissingFact,
                        span,
                    ));
                };
                let mut cleanup = extra;
                cleanup.push(proof);
                (proof, cleanup)
            }
        };
        let (_, variant, _) = self.variant(case.root, case.case, span)?;
        let condition = self.variant_test(owner, variant, false, span)?;
        let matched = self.body.block();
        let missed = self.body.block();
        self.terminate(
            RTerm::Branch {
                condition,
                when_true: matched,
                when_false: missed,
            },
            span,
        )?;
        self.block = Some(missed);
        self.terminate(RTerm::Abort(RAbort::UnmatchedWhen), span)?;
        self.block = Some(matched);
        let loan = self.select_borrowed_case(case, owner, span)?;
        cleanup.push(loan);
        Ok((loan, cleanup))
    }

    fn nullable_enum_proof(
        &mut self,
        root_ty: lang_frontend::type_checking::UnitTypeId,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        span: Span,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        use crate::ssa::model::{EntityType, LoanKind};
        use crate::ssa::refine::body::ROp;
        use lang_frontend::type_checking::UnitTypeKind;
        let Some(declared) = self.symbol_type(symbol) else {
            return Ok(None);
        };
        let Some(UnitTypeKind::Nullable(inner)) = self.inputs.typed.types().get(declared) else {
            return Ok(None);
        };
        if self.c(*inner) != root_ty {
            return Ok(None);
        }
        let target = self.ssa_type(declared, span)?;
        let inner_ssa = self.ssa_type(root_ty, span)?;
        let mut extra = Vec::new();
        let owner = if let Some(&loan) = self.borrowed.get(&symbol) {
            if matches!(
                self.body.slots.get(loan.0),
                Some(EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: actual,
                }) if *actual == target
            ) {
                let shared = self.value(
                    ROp::SharedReborrow { source: loan },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target,
                    },
                    span,
                )?;
                extra.push(shared);
                shared
            } else if matches!(
                self.body.slots.get(loan.0),
                Some(EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: actual,
                }) if *actual == target
            ) {
                loan
            } else {
                return Ok(None);
            }
        } else if let Some(&binding) = self.bindings.get(&symbol)
            && !self.dead.contains(&symbol)
            && self.body.slots.get(binding.0) == Some(&EntityType::Value(target))
        {
            binding
        } else {
            return Ok(None);
        };
        let proof = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner_ssa,
        });
        let when_null = self.body.block();
        let when_non_null = self.body.block();
        self.body.blocks[when_non_null.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null,
                when_non_null,
            },
            span,
        )?;
        self.block = Some(when_null);
        self.terminate(RTerm::Abort(RAbort::UnmatchedWhen), span)?;
        self.block = Some(when_non_null);
        Ok(Some((proof, extra)))
    }

    /// 从 owned 可空 MoveOnly 枚举（`own e: E?` / `val e: E?`）取出已收窄分支的 MoveOnly payload：
    /// 先结束该绑定上可能残留的非空视图，再经 `NullBranch` + `NullableTake` 消费 `E?`，
    /// 最后交给 `take_case_payload` 消费 `E` 并释放同 case 的其余 MoveOnly payload。
    pub(in crate::ssa::refine::build) fn take_owned_nullable_case_payload(
        &mut self,
        field: CaseField,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        use crate::ssa::model::{EntityType, LoanKind};
        use crate::ssa::refine::body::ROp;
        use lang_frontend::type_checking::UnitTypeKind;
        let case = field.case;
        let symbol = case.symbol;
        if self.borrowed.contains_key(&symbol) || self.dead.contains(&symbol) {
            return Err(crate::ssa::lowering_support::error(
                crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode,
                span,
            ));
        }
        let Some(declared) = self.symbol_type(symbol) else {
            return Err(crate::ssa::lowering_support::error(
                crate::ssa::lowering_support::LoweringErrorKind::MissingFact,
                span,
            ));
        };
        let Some(UnitTypeKind::Nullable(inner)) = self.inputs.typed.types().get(declared) else {
            return Err(crate::ssa::lowering_support::error(
                crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode,
                span,
            ));
        };
        if self.c(*inner) != case.root {
            return Err(crate::ssa::lowering_support::error(
                crate::ssa::lowering_support::LoweringErrorKind::MissingFact,
                span,
            ));
        }
        let target = self.ssa_type(declared, span)?;
        let inner_ssa = self.ssa_type(case.root, span)?;
        let Some(&binding) = self.bindings.get(&symbol) else {
            return Err(crate::ssa::lowering_support::error(
                crate::ssa::lowering_support::LoweringErrorKind::MissingFact,
                span,
            ));
        };
        if self.body.slots.get(binding.0) != Some(&EntityType::Value(target)) {
            return Err(crate::ssa::lowering_support::error(
                crate::ssa::lowering_support::LoweringErrorKind::InvalidModel,
                span,
            ));
        }
        self.end_views_of(symbol, span)?;
        let proof = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner_ssa,
        });
        let when_null = self.body.block();
        let when_non_null = self.body.block();
        self.body.blocks[when_non_null.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner: binding,
                when_null,
                when_non_null,
            },
            span,
        )?;
        self.block = Some(when_null);
        self.terminate(RTerm::Abort(RAbort::UnmatchedWhen), span)?;
        self.block = Some(when_non_null);
        let non_null = self.value(
            ROp::NullableTake {
                owner: binding,
                proof,
            },
            EntityType::Value(inner_ssa),
            span,
        )?;
        self.consume_views_of(symbol);
        let (_, variant, payload) = self.variant(case.root, case.case, span)?;
        self.take_case_payload(
            non_null,
            (case.root, case.case),
            (variant, payload),
            field.index,
            span,
        )
    }
}
