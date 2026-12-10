//! 调用实参的一级字段（字段级 place 提案 K1）：跟踪槽的一级字段 `r.f` 作为 Borrow 或 Inout 实参时，
//! 以字段身份交给内核，按字段判定重叠（Guide 10）。字段在本文件声明、属于普通主构造器字段时才投影；
//! 其他形状由调用方沿用原有处理（共享成员折算到根，独占成员报告范围外）。
//!
//! 字段的可写性（K2）尚未建模：Inout 字段实参只在字段声明为 `var`、根是可变局部时投影，其余报告
//! 范围外，避免把前端的 L0134 静默放过。
use super::Builder;
use crate::host::bytes;
use koven_offline_kernel::input::{Field, LocalId, Span};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{Expression, Item, NameMarker, VariableKind},
    type_checking::{UnitAggregateProjectionKind, UnitTypeKind},
};

impl Builder<'_> {
    /// `expr` 为 `r.f`（`r` 是跟踪槽、`f` 是本文件声明的字段）时，返回根、字段与诊断区间起点所在的
    /// 字段名区间（直到表达式末尾）；`inout` 时另要求字段可写，不可写报告范围外。
    pub(super) fn field_argument(
        &mut self,
        expr: ExpressionId,
        inout: bool,
    ) -> Result<Option<(LocalId, Field, Span)>, String> {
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
        let declaration = self.src.names.source_units()[symbol.source_unit().index()]
            .resolution()
            .symbols()
            .get(symbol.symbol().index())
            .filter(|s| s.kind() == SymbolKind::Field)
            .ok_or("general: unresolved field symbol")?
            .span();
        if inout
            && !(self.locals[local].mutable && self.field_is_var(local, symbol, declaration)?)
        {
            return Err("general: inout field needs field writability".into());
        }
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
        Ok(Some((local, field, at)))
    }

    /// 根类型主构造器中该字段是否声明为 `var`；找不到声明时按不可写处理。
    fn field_is_var(
        &self,
        local: LocalId,
        symbol: UnitSymbolId,
        declaration: lang_frontend::source::Span,
    ) -> Result<bool, String> {
        let owner = self.type_ids[self.locals[local].ty];
        let Some(UnitTypeKind::Nominal {
            declaration: nominal,
            ..
        }) = self.src.typed.types().get(owner)
        else {
            return Ok(false);
        };
        let decl = &self.src.names.index().declarations()[nominal.index()];
        if decl.source_unit() != symbol.source_unit() {
            return Ok(false);
        }
        let Item::Classifier(classifier) = self.src.item(decl.root())? else {
            return Ok(false);
        };
        Ok(classifier
            .primary_constructor
            .as_ref()
            .and_then(|constructor| {
                constructor
                    .fields
                    .iter()
                    .find(|f| f.name == NameMarker::Present(declaration))
            })
            .is_some_and(|f| matches!(f.kind, VariableKind::Var)))
    }
}
