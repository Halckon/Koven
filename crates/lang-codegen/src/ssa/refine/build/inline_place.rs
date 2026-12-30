//! SPEC-1575：值类字段作独占位置。
//!
//! 值类内联存放，验证器没有「从独占借用取其内联字段的独占借用」这一操作。当前路径拥有的值先拆成各字段，
//! 改写其中一个后按原次序重组；存放在别处的值，可复制字段取出副本、用完写回，其余先以空值换出整个值类，
//! 用完换回。取出与放回之间，除被调用的函数外没有用户代码，而该函数看不到同一个值类。
use lang_frontend::{
    parser::Expression,
    source::Span,
    type_checking::{UnitAggregateProjectionDescriptor, UnitTypeId},
};

use super::{
    Builder,
    value::field::{OwnerLoan, OwnerRef},
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId, SsaTypeKind},
    refine::body::{ROp, Slot},
};

/// 沿字段与下标走到的对象当前位于何处。
#[derive(Clone, Copy, Debug)]
pub(super) enum Reach {
    /// 当前路径独占的值，改写后写回同一个 `Slot`。
    Owned(Slot),
    /// 别处存储的独占借用；`source` 说明换出后如何再次借到它。
    Lent {
        loan: Slot,
        source: Option<LoanSource>,
    },
}

#[derive(Clone, Copy, Debug)]
pub(super) enum LoanSource {
    /// `inout` 形参自身。
    Parameter(Slot),
    Element {
        owner: Slot,
        index: Slot,
    },
    HeapField {
        base: Slot,
        field: usize,
    },
    OwnedHeapField {
        owner: Slot,
        field: usize,
    },
}

/// 归还一个 [`OwnerLoan`] 之后要做的事。
#[derive(Clone, Copy, Debug)]
pub(super) enum Undo {
    /// 从根位置取回被借用改写的值。
    TakeBack {
        slot: Slot,
        place: Slot,
        move_only: bool,
    },
    /// 不再使用拆开的值；最后一个使用者负责重组。
    Close { node: usize },
    /// 把字段的副本写回所在的值类。
    WriteField {
        loan: Slot,
        field: usize,
        value: Slot,
    },
    /// 换回整个值类，销毁占位的空值。
    SwapBack { source: LoanSource, whole: Slot },
}

/// 已拆开、尚未重组的值类。
pub(super) struct OpenedValue {
    whole: Slot,
    aggregate: SsaTypeId,
    fields: Vec<Slot>,
    users: usize,
}

impl OwnerLoan {
    /// 没有自己的借用，只在归还时执行 `undo`。
    fn undo(slot: Slot, undo: Undo) -> Self {
        Self {
            loan: slot,
            scoped: false,
            narrowed: None,
            undo: Some(undo),
        }
    }

    /// 已由别处负责归还的位置。
    pub(super) const fn unscoped(slot: Slot) -> Self {
        Self {
            loan: slot,
            scoped: false,
            narrowed: None,
            undo: None,
        }
    }

    pub(super) const fn scoped(loan: Slot) -> Self {
        Self {
            loan,
            scoped: true,
            narrowed: None,
            undo: None,
        }
    }
}

impl Builder<'_, '_> {
    /// 字段链的根是值类：自有局部、判空后的可空局部、`inout` 形参或当前接收者。
    pub(super) fn inline_root(
        &mut self,
        owner: OwnerRef,
        loans: &mut Vec<OwnerLoan>,
        span: Span,
    ) -> Result<Reach, LoweringError> {
        let current = |receiver: Option<Slot>| {
            receiver
                .map(|loan| Reach::Lent { loan, source: None })
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
        };
        let expression = match owner {
            OwnerRef::This(_) => return current(self.receiver),
            OwnerRef::Expression(expression) => self.ungrouped_expr(expression)?,
        };
        let (payload, name_span) = self.node(expression)?;
        let symbol = match (payload, self.reference(name_span)) {
            (Expression::This, Err(_)) => return current(self.receiver),
            (Expression::Name | Expression::This, Ok(symbol)) => symbol,
            _ => return Err(error(LoweringErrorKind::UnsupportedNode, span)),
        };
        // 循环或 `borrow val` 正借着其中一个字段时，不能拆开或换出整个值。
        if self.iterates_field_of(symbol) {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        if let Some(loan) = self.writable_loan(expression, symbol)? {
            self.end_views_of(symbol, span)?;
            self.forget_narrowing(symbol);
            return Ok(Reach::Lent {
                loan,
                source: Some(LoanSource::Parameter(loan)),
            });
        }
        let narrowed = self
            .inputs
            .typed
            .non_null_use(self.unit(expression))
            .is_some();
        // 可复制的载荷判空后按值保存，没有可以写回的视图。
        if narrowed && self.narrowed_view(expression)?.is_none() {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let owner = self.mutation_owner(expression, symbol, span)?;
        if owner.nullable.is_none() {
            self.end_views_of(symbol, span)?;
            self.forget_narrowing(symbol);
        }
        loans.push(OwnerLoan {
            narrowed: Some(owner),
            ..OwnerLoan::unscoped(owner.slot)
        });
        Ok(Reach::Owned(owner.slot))
    }

    /// 从 `owner_type` 的对象走到它的字段。新借用与归还动作依次记入 `loans`。
    pub(super) fn reach_field(
        &mut self,
        loans: &mut Vec<OwnerLoan>,
        reach: Reach,
        owner_type: UnitTypeId,
        projection: UnitAggregateProjectionDescriptor,
        span: Span,
    ) -> Result<Reach, LoweringError> {
        let field = *self
            .types
            .field_indices
            .get(&(owner_type, projection.field()))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let field_type = self.c(projection.ty());
        let target = self.ssa_type(field_type, span)?;
        if self.is_value_class(owner_type) {
            let whole = match reach {
                Reach::Owned(slot) => slot,
                Reach::Lent { loan, .. } if !self.move_only(field_type) => {
                    let value = self.inline_field_copy(loan, field, target, span)?;
                    loans.push(OwnerLoan::undo(
                        value,
                        Undo::WriteField { loan, field, value },
                    ));
                    return Ok(Reach::Owned(value));
                }
                Reach::Lent { loan, source } => {
                    let source =
                        source.ok_or_else(|| error(LoweringErrorKind::UnsupportedNode, span))?;
                    self.swap_out(loans, loan, source, span)?
                }
            };
            return self.open_value(loans, whole, field, span).map(Reach::Owned);
        }
        let (loan, source) = match reach {
            Reach::Owned(owner) => (
                self.borrow_owned_heap_field(owner, field, target, span)?,
                LoanSource::OwnedHeapField { owner, field },
            ),
            Reach::Lent { loan: base, .. } => (
                self.borrow_exclusive_heap_field(
                    base,
                    owner_type,
                    projection.field(),
                    target,
                    span,
                )?,
                LoanSource::HeapField { base, field },
            ),
        };
        loans.push(OwnerLoan::scoped(loan));
        Ok(Reach::Lent {
            loan,
            source: Some(source),
        })
    }

    /// 独占借用容器的一个元素；下标已经求值。
    pub(super) fn reach_element(
        &mut self,
        loans: &mut Vec<OwnerLoan>,
        reach: Reach,
        index: Slot,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Reach, LoweringError> {
        let owner = reach.slot();
        let loan = self.borrow_exclusive_element(owner, index, target, span)?;
        loans.push(OwnerLoan::scoped(loan));
        Ok(Reach::Lent {
            loan,
            source: Some(LoanSource::Element { owner, index }),
        })
    }

    /// 以独占借用结束：当前路径拥有的值借出其根位置，归还后取回。
    pub(super) fn lend_reach(
        &mut self,
        loans: &mut Vec<OwnerLoan>,
        reach: Reach,
        ty: UnitTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        match reach {
            Reach::Lent { loan, .. } => Ok(loan),
            Reach::Owned(slot) => {
                let loan = self.lend_inline(slot, self.move_only(ty), span)?;
                loans.push(loan);
                Ok(loan.loan)
            }
        }
    }

    /// 借出内联值的根位置；归还借用后把改写过的值取回 `slot`。
    pub(super) fn lend_inline(
        &mut self,
        slot: Slot,
        move_only: bool,
        span: Span,
    ) -> Result<OwnerLoan, LoweringError> {
        let EntityType::Value(target) = self.body.slots[slot.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let (place, loan) = self.root_loan(slot, target, span)?;
        Ok(OwnerLoan {
            undo: Some(Undo::TakeBack {
                slot,
                place,
                move_only,
            }),
            ..OwnerLoan::scoped(loan)
        })
    }

    pub(super) fn undo_inline(&mut self, undo: Undo, span: Span) -> Result<(), LoweringError> {
        match undo {
            Undo::TakeBack {
                slot,
                place,
                move_only,
            } => {
                let op = if move_only {
                    ROp::RootPlaceTake { owner: slot, place }
                } else {
                    ROp::ReadPlace { place }
                };
                let value = self.value(op, self.body.slots[slot.0], span)?;
                self.push(ROp::Alias { source: value }, vec![slot], span)
            }
            Undo::Close { node } => {
                self.opened_values[node].users -= 1;
                if self.opened_values[node].users > 0 {
                    return Ok(());
                }
                let OpenedValue {
                    whole,
                    aggregate,
                    ref mut fields,
                    ..
                } = self.opened_values[node];
                let fields = std::mem::take(fields);
                self.push(
                    ROp::AggregateConstruct { aggregate, fields },
                    vec![whole],
                    span,
                )
            }
            Undo::WriteField { loan, field, value } => self.push(
                ROp::InlineFieldReplace {
                    receiver: loan,
                    field,
                    value,
                },
                Vec::new(),
                span,
            ),
            Undo::SwapBack { source, whole } => {
                let EntityType::Value(target) = self.body.slots[whole.0] else {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                };
                let loan = self.borrow_source(source, target, span)?;
                self.swap_stored(whole, loan, target, span)?;
                self.push(ROp::Drop { owner: whole }, Vec::new(), span)
            }
        }
    }

    /// 读出独占借用中值类的一个可复制字段。
    pub(super) fn inline_field_copy(
        &mut self,
        loan: Slot,
        field: usize,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let shared = self.shared_operand(OwnerLoan::unscoped(loan), span)?;
        let value = self.shared_field_copy(shared.loan, field, target, span)?;
        self.end_owner_loan(shared, span)?;
        Ok(value)
    }

    pub(super) fn shared_field_copy(
        &mut self,
        base: Slot,
        field: usize,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let loan = self.shared_inline_field(base, field, target, span)?;
        let value = self.value(ROp::ReadLoan { loan }, EntityType::Value(target), span)?;
        self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        Ok(value)
    }

    /// 从共享借用中的值类取一个字段的共享借用。
    pub(super) fn shared_inline_field(
        &mut self,
        base: Slot,
        field: usize,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        self.value(
            ROp::SharedFieldLoan { base, field },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )
    }

    /// 拆开 `whole` 并返回其中一个字段。同一次调用从同一个值借出多个字段时只拆一次。
    fn open_value(
        &mut self,
        loans: &mut Vec<OwnerLoan>,
        whole: Slot,
        field: usize,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let open = self
            .opened_values
            .iter()
            .position(|value| value.whole == whole && value.users > 0);
        let node = match open {
            Some(node) => node,
            None => {
                let EntityType::Value(aggregate) = self.body.slots[whole.0] else {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                };
                let Some(SsaTypeKind::Aggregate {
                    fields, ownership, ..
                }) = self.types.ssa_types.get(aggregate.index())
                else {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                };
                let op = match ownership {
                    crate::ssa::model::Ownership::Copyable => {
                        ROp::AggregateCopyExplode { aggregate: whole }
                    }
                    crate::ssa::model::Ownership::MoveOnly => {
                        ROp::AggregateExplode { aggregate: whole }
                    }
                };
                let fields: Vec<_> = fields
                    .iter()
                    .map(|&field| self.body.slot(EntityType::Value(field)))
                    .collect();
                self.push(op, fields.clone(), span)?;
                self.opened_values.push(OpenedValue {
                    whole,
                    aggregate,
                    fields,
                    users: 0,
                });
                self.opened_values.len() - 1
            }
        };
        self.opened_values[node].users += 1;
        loans.push(OwnerLoan::undo(whole, Undo::Close { node }));
        self.opened_values[node]
            .fields
            .get(field)
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
    }

    /// 以空值换出 `loan` 处的整个值类；换出时该借用随之结束，换回时按 `source` 重新借到。
    fn swap_out(
        &mut self,
        loans: &mut Vec<OwnerLoan>,
        loan: Slot,
        source: LoanSource,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let EntityType::Loan { target, .. } = self.body.slots[loan.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let shared = self.shared_operand(OwnerLoan::unscoped(loan), span)?;
        let whole = self.vacant_value(shared.loan, target, span)?;
        self.end_owner_loan(shared, span)?;
        let loan = self.take_place_loan(loans, loan, Some(source), target, span)?;
        self.swap_stored(whole, loan, target, span)?;
        loans.push(OwnerLoan::undo(whole, Undo::SwapBack { source, whole }));
        Ok(whole)
    }

    /// 交换局部 `whole` 与独占借用 `loan` 处的值，两份借用随之结束。
    pub(super) fn swap_stored(
        &mut self,
        whole: Slot,
        loan: Slot,
        target: SsaTypeId,
        span: Span,
    ) -> Result<(), LoweringError> {
        let (_, root) = self.root_loan(whole, target, span)?;
        self.push(
            ROp::ProjectedSwap {
                root: Some(whole),
                loans: [root, loan],
            },
            vec![whole],
            span,
        )
    }

    fn root_loan(
        &mut self,
        owner: Slot,
        target: SsaTypeId,
        span: Span,
    ) -> Result<(Slot, Slot), LoweringError> {
        let place = self.value(ROp::RootPlace { owner }, EntityType::Place(target), span)?;
        let kind = LoanKind::Exclusive;
        let loan = self.value(
            ROp::BorrowBegin { place, kind },
            EntityType::Loan { kind, target },
            span,
        )?;
        Ok((place, loan))
    }

    pub(super) fn borrow_source(
        &mut self,
        source: LoanSource,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let op = match source {
            LoanSource::Parameter(source) => ROp::ExclusiveRootReborrow { source },
            LoanSource::HeapField { base, field } => ROp::ExclusiveHeapFieldLoan { base, field },
            LoanSource::Element { owner, index } => {
                return self.borrow_exclusive_element(owner, index, target, span);
            }
            LoanSource::OwnedHeapField { owner, field } => {
                return self.borrow_owned_heap_field(owner, field, target, span);
            }
        };
        let kind = LoanKind::Exclusive;
        self.value(op, EntityType::Loan { kind, target }, span)
    }

    /// 与 `loan` 处同类型、析构时没有可观察动作的占位值。准入已确认每个字段都能造出。
    fn vacant_value(
        &mut self,
        loan: Slot,
        ty: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let op = match self.types.ssa_types.get(ty.index()) {
            Some(SsaTypeKind::SequentialContainer { .. }) => ROp::ContainerConstruct {
                container: ty,
                elements: Vec::new(),
            },
            Some(SsaTypeKind::MapContainer { .. }) => ROp::MapConstruct { map_type: ty },
            Some(SsaTypeKind::StringOwner) => ROp::StringLiteral {
                string: ty,
                bytes: Vec::new(),
            },
            Some(SsaTypeKind::NullableHandle { .. } | SsaTypeKind::InlineNullable { .. }) => {
                ROp::NullableNull { nullable: ty }
            }
            Some(SsaTypeKind::Aggregate {
                fields,
                ownership: crate::ssa::model::Ownership::MoveOnly,
                ..
            }) => {
                let mut vacant = Vec::with_capacity(fields.len());
                for (index, &field) in fields.iter().enumerate() {
                    let base = self.shared_inline_field(loan, index, field, span)?;
                    vacant.push(self.vacant_value(base, field, span)?);
                    self.push(ROp::BorrowEnd { loan: base }, Vec::new(), span)?;
                }
                ROp::AggregateConstruct {
                    aggregate: ty,
                    fields: vacant,
                }
            }
            _ => ROp::ReadLoan { loan },
        };
        self.value(op, EntityType::Value(ty), span)
    }

    /// `owner` 是值类的赋值目标：直接写入它的存储。
    pub(super) fn inline_owner_loans(
        &mut self,
        owner: OwnerRef,
        owner_type: UnitTypeId,
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        let mut loans = Vec::new();
        let reach = self.inline_root(owner, &mut loans, span)?;
        let loan = self.lend_reach(&mut loans, reach, owner_type, span)?;
        if loans.is_empty() {
            loans.push(OwnerLoan::unscoped(loan));
        }
        Ok(loans)
    }

    /// 按相反次序归还一组借用。
    pub(super) fn end_owner_loans(
        &mut self,
        loans: Vec<OwnerLoan>,
        span: Span,
    ) -> Result<(), LoweringError> {
        for loan in loans.into_iter().rev() {
            self.end_owner_loan(loan, span)?;
        }
        Ok(())
    }
}

impl Reach {
    pub(super) const fn slot(self) -> Slot {
        match self {
            Self::Owned(slot) | Self::Lent { loan: slot, .. } => slot,
        }
    }
}
