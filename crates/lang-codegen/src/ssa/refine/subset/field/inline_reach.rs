//! SPEC-1575：值类字段作独占位置的准入，与构造端 `build/inline_place.rs` 一一对应。
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{
        LoanKind, UnitLoanFact, UnitLoanTarget, UnitOwnershipPlace, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    parser::Expression,
    type_checking::{
        Copyability, ParameterMode, UnitAggregateProjectionDescriptor, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitTypeId, UnitTypeKind,
    },
};

use super::{super::receiver::Owner, Checker};

/// 沿字段与下标走到的对象位于何处。
#[derive(Clone, Copy)]
pub(in crate::ssa::refine::subset) enum Reach {
    /// 当前路径独占的值，可以拆开再重组。
    Owned,
    /// 别处存储的独占借用；`swappable` 时可以换出整个值再换回。
    Lent { swappable: bool },
}

impl Checker<'_, '_> {
    /// `expression` 是以可独占访问的根开始、每层都是普通类或值类直接字段的投影链时，返回末端字段
    /// 的类型与位置。
    pub(in crate::ssa::refine::subset) fn exclusive_field(
        &self,
        expression: ExpressionId,
    ) -> Option<(UnitTypeId, Reach)> {
        let projection = self
            .inputs
            .typed
            .aggregate_projection(self.id(self.ungrouped(expression)))
            .filter(|field| field.kind() == UnitAggregateProjectionKind::Field)?;
        let (owner, reach) = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(inner) => {
                if inner.source_unit() != self.inputs.source_unit {
                    return None;
                }
                let inner = inner.expression();
                self.exclusive_field(inner)
                    .or_else(|| self.exclusive_root(inner))?
            }
            UnitAggregateProjectionReceiver::This(declaration) => (
                self.owner_type(Owner::This(declaration), ParameterMode::Inout)?,
                Reach::Lent { swappable: false },
            ),
        };
        self.reach_field(owner, reach, projection)
    }

    /// 走到 `owner` 的一个字段；值类中不可复制的字段要求能拆开或换出整个值类。
    pub(in crate::ssa::refine::subset) fn reach_field(
        &self,
        owner: UnitTypeId,
        reach: Reach,
        projection: UnitAggregateProjectionDescriptor,
    ) -> Option<(UnitTypeId, Reach)> {
        let field = self.c(projection.ty());
        if self.class_field(owner, projection.field()) {
            return Some((field, Reach::Lent { swappable: true }));
        }
        let movable = self.nominal_field(owner, projection.field())
            && (matches!(reach, Reach::Owned)
                || self.copyability_of(field) == Copyability::Copyable
                || matches!(reach, Reach::Lent { swappable: true }) && self.has_vacant(owner));
        movable.then_some((field, Reach::Owned))
    }

    /// `owner.f = v` 中 `owner` 的类型：可独占访问的根，或根上的字段链。
    pub(in crate::ssa::refine::subset) fn assigned_owner(
        &self,
        receiver: UnitAggregateProjectionReceiver,
    ) -> Option<UnitTypeId> {
        match receiver {
            UnitAggregateProjectionReceiver::Expression(owner) => {
                if owner.source_unit() != self.inputs.source_unit {
                    return None;
                }
                let owner = owner.expression();
                self.nested_field_owner(owner)
                    .or_else(|| self.exclusive_root(owner).map(|(ty, _)| ty))
            }
            UnitAggregateProjectionReceiver::This(declaration) => {
                self.owner_type(Owner::This(declaration), ParameterMode::Inout)
            }
        }
    }

    /// 字段链的根。值类的根还须没有别的借用经过它，因为改写会拆开或换出整个值。
    fn exclusive_root(&self, expression: ExpressionId) -> Option<(UnitTypeId, Reach)> {
        let root = self.ungrouped(expression);
        let owner = self
            .owner_type(Owner::Expression(expression), ParameterMode::Inout)
            .or_else(|| self.narrowed_value_owner(root))?;
        let symbol = match (
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(root)
                .ok()?
                .payload(),
            self.reference(root),
        ) {
            (Expression::Name | Expression::This, Some(symbol)) => symbol,
            _ => return Some((owner, Reach::Lent { swappable: false })),
        };
        let lent = self.parameter_mode(symbol) == Some(ParameterMode::Inout)
            && self.inputs.typed.non_null_use(self.id(root)).is_none();
        if self.class(owner) {
            return Some((owner, Reach::Lent { swappable: false }));
        }
        self.value_root_unshared(root, symbol, lent).then_some((
            owner,
            if lent {
                Reach::Lent { swappable: true }
            } else {
                Reach::Owned
            },
        ))
    }

    /// 判空后的 MoveOnly 值类：载荷取出后改写，再放回可空绑定。
    pub(in crate::ssa::refine::subset) fn narrowed_value_owner(
        &self,
        root: ExpressionId,
    ) -> Option<UnitTypeId> {
        let proof = self.inputs.typed.non_null_use(self.id(root))?;
        let owner = self.c(proof.narrowed_type());
        (self.move_value_class(owner) && self.narrowed_owned_container(root, owner))
            .then_some(owner)
    }

    /// 与 `root` 同时有效的借用都不经过 `symbol`。可复制的共享实参先复制再传；独占实参与独占接收者
    /// 直到调用前才借出，自有值可以由它们共用一次拆开，`inout` 形参则不行。
    fn value_root_unshared(&self, root: ExpressionId, symbol: UnitSymbolId, lent: bool) -> bool {
        let through = |place: &UnitOwnershipPlace| place.root() == symbol;
        let root_id = self.id(root);
        let is_outer = |expression: ExpressionId| self.covers_call(self.id(expression), root_id);
        // 来源包含 `root` 的借用就是这次改写自己。
        let itself = is_outer;
        // `inout` 形参的直接可复制字段各自取出副本再写回，互不影响。
        let copied_field = |loan: &UnitLoanFact| {
            matches!(loan.target(), UnitLoanTarget::Place(place) if place.fields().len() == 1)
                && self
                    .expression_type_of(loan.argument())
                    .is_some_and(|ty| self.copyability_of(ty) == Copyability::Copyable)
        };
        let loans = || {
            self.inputs.owned.loans().iter().filter(|loan| {
                matches!(loan.target(), UnitLoanTarget::Place(place) if through(place))
                    && is_outer(loan.call().expression())
            })
        };
        let separate =
            lent && loans().all(|loan| loan.kind() == LoanKind::Shared || copied_field(loan));
        !loans().any(|loan| {
            !itself(loan.argument().expression())
                && match loan.kind() {
                    LoanKind::Exclusive => lent && !separate,
                    LoanKind::Shared => !self
                        .expression_type_of(loan.argument())
                        .is_some_and(|ty| self.copyability_of(ty) == Copyability::Copyable),
                }
        }) && !self.covering_receivers(root_id).any(|fact| {
            matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place) if through(place))
                && (lent || fact.kind() == UnitReceiverOwnershipKind::SharedLoan)
                && !matches!(fact.source(),
                    lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(source)
                        if itself(source.expression()))
        })
    }

    /// 能造出析构时没有可观察动作的占位值。
    fn has_vacant(&self, ty: UnitTypeId) -> bool {
        if self.copyability_of(ty) == Copyability::Copyable {
            return true;
        }
        match self.kind(ty) {
            Some(UnitTypeKind::Nullable(_)) => true,
            Some(UnitTypeKind::Builtin(lang_frontend::type_checking::BuiltinType::String)) => true,
            Some(UnitTypeKind::Intrinsic { constructor, .. }) => {
                use lang_frontend::type_checking::IntrinsicTypeConstructor as C;
                matches!(
                    constructor,
                    C::Array | C::List | C::MutableList | C::Map | C::MutableMap
                )
            }
            Some(UnitTypeKind::Nominal { .. }) => self
                .value_fields(ty)
                .is_some_and(|fields| fields.iter().all(|&field| self.has_vacant(field))),
            _ => false,
        }
    }
}
