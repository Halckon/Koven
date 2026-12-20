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
    type_checking::{
        Copyability, ExpressionCategory, NominalKind, ParameterMode, UnitAggregateProjectionKind,
        UnitCallArgumentDescriptor, UnitTypeId, UnitTypeKind,
    },
};
use lang_frontend_kernel::input::{
    Argument, Field, FieldAccess, FieldPlace, LocalId, Mode, Parameter, Root, Span, TypeClass,
};

/// 额外的 Borrow 实参事实。借用调用可延续其实际来源，可空包装只读取源字段。
pub(super) enum BorrowOperand {
    Call(ExpressionId, UnitTypeId),
    NullableField,
}

impl Builder<'_> {
    /// 同轮选中的 Borrow 形参若要求把可复制字段 T 包装为 T?，实际借用的是临时包装。
    /// 只按已解析的纯字段链处理；普通借用、借用调用和元素转换沿用各自的投影。
    pub(super) fn borrow_operand(
        &self,
        value: ExpressionId,
        binding: UnitCallArgumentDescriptor,
        free_call: Option<ExpressionId>,
    ) -> Result<Option<BorrowOperand>, String> {
        if binding.mode() != ParameterMode::Borrow {
            return Ok(None);
        }
        let typed = self.src.typed;
        let parameter = binding.parameter_type();
        if binding.category() == ExpressionCategory::Place
            && let Some(UnitTypeKind::Nullable(payload)) = typed.types().get(parameter)
            && typed.expression_type(self.src.id(value)) == Some(*payload)
            && typed.copyability(*payload) == Copyability::Copyable
            && matches!(
                self.src.expression(self.ungroup(value)?)?.payload(),
                Expression::Member { safe: false, .. }
            )
            && self.chain_root(value)?.is_some()
        {
            return Ok(Some(BorrowOperand::NullableField));
        }
        Ok(free_call.map(|call| BorrowOperand::Call(call, parameter)))
    }

    /// 有前序整根交付或重叠的普通独占时，源字段的读取必定被拒绝。交由同一次调用
    /// 按前缀检查，用末级名称标记拒绝。其余读取当场结束，不能为后续实参保留源字段。
    pub(super) fn read_nullable_field(
        &mut self,
        inner: ExpressionId,
        parameters: &mut Vec<Parameter>,
        taken: &mut Vec<Argument>,
    ) -> Result<bool, String> {
        let Some((local, _)) = self.member_root(inner)? else {
            return Ok(false);
        };
        let first = self
            .first_field(inner)?
            .ok_or("general: unproven nullable field")?;
        self.field_tail(Some(inner), Some(first))?;
        let at = self.return_read_span(inner)?;
        let reserved = self
            .pending
            .last()
            .is_some_and(|frame| frame.reserved_receiver);
        let blocked = parameters
            .iter()
            .zip(taken.iter())
            .skip(usize::from(reserved))
            .any(|(param, arg)| {
                arg.local == local
                    && (super::takes_whole_root(param, arg)
                        && self.types[param.ty] != TypeClass::Copyable
                        || param.mode == Mode::Inout
                            && arg.field.is_none_or(|p| p.field.span == first.field.span))
            });
        if blocked {
            parameters.push(Parameter {
                ty: first.field.ty,
                mode: Mode::Shared,
            });
            taken.push(Argument {
                local,
                span: at,
                field: Some(first),
                element: None,
                receiver: false,
                name: Some(at),
            });
        } else {
            self.read(local, at);
        }
        Ok(true)
    }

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

    /// 调用实参和字段链前缀允许名称根外的透明括号，例如 `(h).left`。写入仍要求直接名称。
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

    /// 补齐持有或分量移出的字段声明路径。一级字段已由 field_place 核对，从第二级开始逐项
    /// 绑定实际 receiver 的实例化类型。声明来自其他文件时不能用名称或使用位置代替其身份。
    pub(super) fn field_tail(
        &mut self,
        chain: Option<ExpressionId>,
        first: Option<FieldPlace>,
    ) -> Result<Box<[FieldPlace]>, String> {
        let (Some(mut member), Some(_)) = (chain, first) else {
            return Ok(Box::default());
        };
        let mut tail = Vec::new();
        member = self.ungroup(member)?;
        while let Expression::Member {
            receiver,
            safe: false,
            ..
        } = self.src.expression(member)?.payload()
        {
            let receiver = *receiver;
            let inner = self.ungroup(receiver)?;
            if matches!(self.src.expression(inner)?.payload(), Expression::Name) {
                break;
            }
            let (symbol, declaration, ty) = self
                .projected_field(member)
                .ok_or("general: unresolved field path")?;
            let owner = self
                .src
                .typed
                .expression_type(self.src.id(receiver))
                .ok_or("general: unresolved field path owner")?;
            let access = self
                .field_access(owner, symbol, declaration)?
                .ok_or("general: unproven field path")?;
            let field = Field {
                owner: self.type_index(owner, self.class_of(owner)?),
                ty: self.type_index(ty, self.class_of(ty)?),
                span: bytes(declaration),
            };
            tail.push(FieldPlace { field, access });
            member = inner;
        }
        tail.reverse();
        Ok(tail.into_boxed_slice())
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
