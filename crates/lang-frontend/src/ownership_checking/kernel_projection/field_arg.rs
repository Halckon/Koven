//! 调用实参的一级字段（字段级 place 提案 K1、K2）：跟踪槽的一级字段 `r.f` 作为 Borrow 或 Inout 实参时，
//! 以字段身份与可写规则交给内核，按字段判定重叠（Guide 10），Inout 字段的可写性由内核按规则与根判定
//! （前端 `is_mutable_place`，L0134）。字段须由根类型在本文件的主构造器中声明才投影；其他形状（含
//! `Box`、`Rc` 等根类型并非字段所属类型的情形）由调用方沿用原有处理（共享成员折算到根，独占成员
//! 报告范围外）。另判定根类型是否为普通 class，用于标出 handle 的 Inout
//! receiver（K3，前端 `is_mutable_receiver_place`）。
use super::Builder;
use super::source::bytes;
use crate::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{ClassifierKind, Expression, Item, NameMarker, VariableKind},
    type_checking::{NominalKind, UnitAggregateProjectionKind, UnitTypeId, UnitTypeKind},
};
use lang_frontend_kernel::input::{
    Argument, Field, FieldAccess, FieldPlace, LocalId, Mode, Parameter, Root, Span, TypeClass,
};

impl Builder<'_> {
    /// 部分移出一定失败，不交付根，也不阻止后续操作数的瞬时读取。
    pub(super) fn rejected_field_move(&self, param: &Parameter, arg: &Argument) -> bool {
        param.mode == Mode::Own
            && arg.field.is_some()
            && self.types[param.ty] != TypeClass::Copyable
    }

    /// `expr` 为 `r.f`（`r` 是跟踪槽、`f` 是根类型在本文件主构造器中声明的字段）时，返回根、字段及其
    /// 可写规则与诊断区间起点所在的字段名区间（直到表达式末尾）。
    pub(super) fn field_argument(
        &mut self,
        expr: ExpressionId,
    ) -> Result<Option<(LocalId, FieldPlace, Span)>, String> {
        self.field_place(expr, false)
    }

    /// 调用实参允许名称根外的透明括号，例如 `(h).left`。写入和借用局部保留原直接名称要求。
    pub(super) fn field_place(
        &mut self,
        expr: ExpressionId,
        grouped_root: bool,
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
        let root = if grouped_root {
            self.ungroup(*receiver)?
        } else {
            *receiver
        };
        if !matches!(self.src.expression(root)?.payload(), Expression::Name) {
            return Ok(None);
        }
        let Some(super::Val::Place(local, _)) = self.name(root)? else {
            return Ok(None);
        };
        let Some((symbol, declaration, ty)) = self.projected_field(expr) else {
            return Ok(None);
        };
        let Some(owner) = self.type_ids[self.locals[local].ty] else {
            return Ok(None);
        };
        let Some(access) = self.field_access(owner, symbol, declaration)? else {
            return Ok(None);
        };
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

    /// `expr` 是字段投影时返回字段符号、声明区间与字段类型；字段声明须属于本输入的源码，enum 变体
    /// 载荷等非字段符号返回 `None`。
    fn projected_field(
        &self,
        expr: ExpressionId,
    ) -> Option<(UnitSymbolId, crate::source::Span, UnitTypeId)> {
        let projection = self
            .src
            .typed
            .aggregate_projection(self.src.id(expr))
            .filter(|p| p.kind() == UnitAggregateProjectionKind::Field)?;
        let symbol = projection.field();
        if symbol.source_unit() != self.src.unit {
            return None;
        }
        let declaration = self.src.names.source_units()[symbol.source_unit().index()]
            .resolution()
            .symbols()
            .get(symbol.symbol().index())
            .filter(|s| s.kind() == SymbolKind::Field)
            .map(|s| s.span())?;
        Some((symbol, declaration, projection.ty()))
    }

    /// 成员表达式 `expr`（`receiver.f`）的字段 `f` 在 receiver 类型上的可写规则（SPEC-1015）；不是
    /// 本文件主构造器中声明的字段时返回 `None`。
    pub(super) fn member_field_access(
        &self,
        expr: ExpressionId,
        receiver: ExpressionId,
    ) -> Result<Option<FieldAccess>, String> {
        let Some((symbol, declaration, _)) = self.projected_field(expr) else {
            return Ok(None);
        };
        let Some(owner) = self.src.typed.expression_type(self.src.id(receiver)) else {
            return Ok(None);
        };
        self.field_access(owner, symbol, declaration)
    }

    /// 选择字段诊断区间及捕获代理。原本只读的字段须保留其字段权限。
    pub(super) fn field_writable(&self, local: LocalId, access: FieldAccess) -> bool {
        let root = &self.locals[local];
        match access {
            FieldAccess::ReadOnly => false,
            FieldAccess::Payload => !matches!(root.root, Root::Shared | Root::Captured),
            FieldAccess::Inline => {
                matches!(root.root, Root::Owned | Root::Exclusive) && root.mutable
            }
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
    /// class（payload）与其余类型（内联）。所属类型不是声明该字段的本文件 classifier 时返回 `None`。
    fn field_access(
        &self,
        owner: UnitTypeId,
        symbol: UnitSymbolId,
        declaration: crate::source::Span,
    ) -> Result<Option<FieldAccess>, String> {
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
