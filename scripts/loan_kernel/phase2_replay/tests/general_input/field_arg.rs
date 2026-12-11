//! 调用实参的一级字段（字段级 place 提案 K1、K2）：跟踪槽的一级字段 `r.f` 作为 Borrow 或 Inout 实参时，
//! 以字段身份与可写规则交给内核，按字段判定重叠（Guide 10），Inout 字段的可写性由内核按规则与根判定
//! （前端 `is_mutable_place`，L0134）。字段须由根类型在本文件的主构造器中声明才投影；其他形状（含
//! `Box`、`Rc` 等根类型并非字段所属类型的情形）由调用方沿用原有处理（共享成员折算到根，独占成员
//! 报告范围外）。另判定根类型是否为普通 class，用于标出 handle 的 Inout
//! receiver（K3，前端 `is_mutable_receiver_place`）。
use super::Builder;
use crate::host::bytes;
use koven_offline_kernel::input::{Field, FieldAccess, FieldPlace, LocalId, Root, Span};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{ClassifierKind, Expression, Item, NameMarker, VariableKind},
    type_checking::{NominalKind, UnitAggregateProjectionKind, UnitTypeKind},
};

impl Builder<'_> {
    /// `expr` 为 `r.f`（`r` 是跟踪槽、`f` 是根类型在本文件主构造器中声明的字段）时，返回根、字段及其
    /// 可写规则与诊断区间起点所在的字段名区间（直到表达式末尾）。
    pub(super) fn field_argument(
        &mut self,
        expr: ExpressionId,
    ) -> Result<Option<(LocalId, FieldPlace, Span)>, String> {
        let node = self.src.expression(expr)?;
        let Expression::Member {
            receiver,
            name_span,
            safe: false,
            ..
        } = node.payload()
        else {
            return Ok(None);
        };
        if !matches!(self.src.expression(*receiver)?.payload(), Expression::Name) {
            return Ok(None);
        }
        let Some(super::Val::Place(local, _)) = self.name(*receiver)? else {
            return Ok(None);
        };
        let Some(projection) = self
            .src
            .typed
            .aggregate_projection(self.src.id(expr))
            .filter(|p| p.kind() == UnitAggregateProjectionKind::Field)
        else {
            return Ok(None);
        };
        let symbol = projection.field();
        // 字段声明区间须属于本输入的源码。
        if symbol.source_unit() != self.src.unit {
            return Ok(None);
        }
        // enum 变体载荷等非字段符号沿用原有处理。
        let Some(declaration) = self.src.names.source_units()[symbol.source_unit().index()]
            .resolution()
            .symbols()
            .get(symbol.symbol().index())
            .filter(|s| s.kind() == SymbolKind::Field)
            .map(|s| s.span())
        else {
            return Ok(None);
        };
        let Some(access) = self.field_access(local, symbol, declaration)? else {
            return Ok(None);
        };
        let ty = projection.ty();
        let class = self.class_of(ty)?;
        let field = Field {
            owner: self.locals[local].ty,
            ty: self.type_index(ty, class),
            span: bytes(declaration),
        };
        let span = bytes(node.span());
        let at = Span {
            start: bytes(*name_span).start,
            end: span.end,
        };
        Ok(Some((local, FieldPlace { field, access }, at)))
    }

    /// 字段在该根上是否可写，与内核 `check_call` 的判定相同；只用于选择诊断区间的起点。
    pub(super) fn field_writable(&self, local: LocalId, access: FieldAccess) -> bool {
        let root = &self.locals[local];
        match access {
            FieldAccess::ReadOnly => false,
            FieldAccess::Payload => root.root != Root::Shared,
            FieldAccess::Inline => root.mutable,
        }
    }

    /// receiver 表达式的类型是否为普通 class（前端 `expression_nominal_kind`：取表达式在智能转换后的
    /// 类型，不看局部的声明类型）：其 Inout receiver 独占的是 payload，只要求根能力不是 Shared。
    pub(super) fn class_handle(&self, expr: ExpressionId) -> Result<bool, String> {
        let typed = self.src.typed;
        // 非安全调用的 receiver 在智能转换后不可空（`p?.step()` 不投影），无需像前端那样剥去可空。
        let ty = typed
            .expression_type(self.src.id(expr))
            .ok_or("general: unresolved receiver type")?;
        let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(ty) else {
            return Ok(false);
        };
        Ok(typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| nominal.kind() == NominalKind::Class))
    }

    /// 字段的可写规则：在根类型的主构造器中找到该字段时，`val` 不可写；`var` 按所属类型区分普通
    /// class（payload）与其余类型（内联）。根类型不是声明该字段的本文件 classifier 时返回 `None`。
    fn field_access(
        &self,
        local: LocalId,
        symbol: UnitSymbolId,
        declaration: lang_frontend::source::Span,
    ) -> Result<Option<FieldAccess>, String> {
        let owner = self.type_ids[self.locals[local].ty];
        let Some(UnitTypeKind::Nominal {
            declaration: nominal,
            ..
        }) = self.src.typed.types().get(owner)
        else {
            return Ok(None);
        };
        let decl = &self.src.names.index().declarations()[nominal.index()];
        if decl.source_unit() != symbol.source_unit() {
            return Ok(None);
        }
        let Item::Classifier(classifier) = self.src.item(decl.root())? else {
            return Ok(None);
        };
        let Some(field) = classifier
            .primary_constructor
            .as_ref()
            .and_then(|constructor| {
                constructor
                    .fields
                    .iter()
                    .find(|f| f.name == NameMarker::Present(declaration))
            })
        else {
            return Ok(None);
        };
        Ok(Some(match (&field.kind, &classifier.kind) {
            (VariableKind::Var, ClassifierKind::Class { .. }) => FieldAccess::Payload,
            (VariableKind::Var, _) => FieldAccess::Inline,
            _ => FieldAccess::ReadOnly,
        }))
    }
}
