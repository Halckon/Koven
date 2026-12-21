//! 分量移出（剩余分组 6）。Guide 08、12 禁止部分移动：被消费的表达式若是移动专属的字段或元素，
//! 投影为内核的 `Op::MoveComponent`，由内核按借用冲突、根可用性、分量与根的种类给出拒绝。
use super::source::bytes;
use super::{Builder, Val};
use crate::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    parser::Expression,
    source::Span as SourceSpan,
    type_checking::{
        Copyability, NominalKind, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitTypeId, UnitTypeKind,
    },
};
use lang_frontend_kernel::input::{
    Argument, BorrowId, BorrowKind, FieldPlace, LocalId, Mode, Op, Root, Span, TypeClass,
};

impl Builder<'_> {
    /// Exact `val` initializers outside loops. SPEC-0935 consumes an owned
    /// carrier only for a direct active case payload. The two invalid forms
    /// below stay component rejections and do not consume the carrier.
    pub(super) fn project_case_initializer(
        &mut self,
        expr: ExpressionId,
        destination: UnitTypeId,
    ) -> Result<bool, String> {
        if self.within_loop() {
            return Ok(false);
        }
        let Some((receiver, name_span, field)) = self.move_only_field(expr, destination)? else {
            return Ok(false);
        };
        if let Some(local) = self.active_case_payload(receiver, field)? {
            if self.locals[local].root == Root::Owned {
                self.push(Op::Move(local), bytes(name_span));
                return Ok(true);
            }
            // A Shared/Borrow or Exclusive/Inout root cannot be consumed.
            return self.reject_proven_case_component(expr, local, name_span);
        }

        // A field *of* the active payload of an owned case is not the case's
        // own payload slot. Restrict this to exactly one ordinary class field.
        let typed = self.src.typed;
        let Some(payload_ty) = typed.expression_type(self.src.id(receiver)) else {
            return Ok(false);
        };
        let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(payload_ty) else {
            return Ok(false);
        };
        if !typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| nominal.kind() == NominalKind::Class)
        {
            return Ok(false);
        }
        let Some((root, _, payload)) = self.move_only_field(receiver, payload_ty)? else {
            return Ok(false);
        };
        let Some(local) = self.active_case_payload(root, payload)? else {
            return Ok(false);
        };
        if self.locals[local].root != Root::Owned {
            return Ok(false);
        }
        self.reject_proven_case_component(expr, local, name_span)
    }

    fn move_only_field(
        &self,
        expr: ExpressionId,
        destination: UnitTypeId,
    ) -> Result<Option<(ExpressionId, SourceSpan, UnitSymbolId)>, String> {
        let Expression::Member {
            receiver,
            name_span,
            safe: false,
            ..
        } = *self.src.expression(expr)?.payload()
        else {
            return Ok(None);
        };
        let typed = self.src.typed;
        let expression = self.src.id(expr);
        let Some(projection) = typed.aggregate_projection(expression) else {
            return Ok(None);
        };
        Ok((projection.kind() == UnitAggregateProjectionKind::Field
            && projection.expression() == expression
            && projection.receiver()
                == UnitAggregateProjectionReceiver::Expression(self.src.id(receiver))
            && projection.ty() == destination
            && typed.expression_type(expression) == Some(destination)
            && typed.copyability(destination) == Copyability::MoveOnly)
            .then_some((receiver, name_span, projection.field())))
    }

    fn active_case_payload(
        &self,
        receiver: ExpressionId,
        field: UnitSymbolId,
    ) -> Result<Option<LocalId>, String> {
        if !matches!(self.src.expression(receiver)?.payload(), Expression::Name) {
            return Ok(None);
        }
        let Some(Val::Place(local, _)) = self.name(receiver)? else {
            return Ok(None);
        };
        let typed = self.src.typed;
        let Some(UnitTypeKind::EnumCase { root, case }) = typed
            .expression_type(self.src.id(receiver))
            .and_then(|ty| typed.types().get(ty))
        else {
            return Ok(None);
        };
        if Some(*root) != self.type_ids[self.locals[local].ty]
            || typed.copyability(*root) != Copyability::MoveOnly
        {
            return Ok(None);
        }
        let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(*root) else {
            return Ok(None);
        };
        let Some(nominal) = typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
        else {
            return Ok(None);
        };
        Ok((nominal.kind() == NominalKind::EnumClass
            && nominal.enum_cases().iter().any(|variant| {
                variant.type_symbol() == *case
                    && variant
                        .payloads()
                        .iter()
                        .any(|payload| payload.symbol() == field)
            }))
        .then_some(local))
    }

    fn reject_proven_case_component(
        &mut self,
        expr: ExpressionId,
        local: LocalId,
        name_span: SourceSpan,
    ) -> Result<bool, String> {
        let span = bytes(name_span);
        let place = Argument {
            local,
            span,
            field: self.first_field(expr)?,
            element: None,
            receiver: false,
            name: None,
        };
        self.push(
            Op::MoveComponent {
                place,
                tail: Box::default(),
                element: false,
            },
            span,
        );
        Ok(true)
    }

    /// 一级字段可直接参加 CallUnit。多级字段移出通常由 MoveComponent 逐级比较，须先为
    /// 同调用前面的共享实参保留各自的声明路径。前序整根交付或父级独占已覆盖整个前缀，
    /// 此时把前缀交给 CallUnit，按实参次序检查根可用性和独占冲突。
    pub(super) fn prepare_field_operand(
        &mut self,
        expr: ExpressionId,
        mode: Mode,
        folded_at: &[(usize, ExpressionId)],
        held: &mut Vec<BorrowId>,
    ) -> Result<Option<(LocalId, FieldPlace, Span)>, String> {
        let direct = self.field_place(expr, true)?;
        if direct.is_some()
            || mode != Mode::Own
            || !matches!(
                self.src.expression(expr)?.payload(),
                Expression::Member { .. }
            )
            || !self.component(expr)?
        {
            return Ok(direct);
        }
        let Some((place, false)) = self.component_place(expr)? else {
            return Ok(None);
        };
        let (Some(first), Some(frame)) = (place.field, self.pending.last()) else {
            return Ok(None);
        };
        let mut shared = Vec::new();
        for (index, (param, arg)) in frame.parameters.iter().zip(&frame.arguments).enumerate() {
            if arg.local != place.local {
                continue;
            }
            if super::takes_whole_root(param, arg)
                || param.mode == Mode::Inout
                    && arg
                        .field
                        .is_none_or(|field| field.field.span == first.field.span)
            {
                self.field_tail(Some(expr), Some(first))?;
                return Ok(Some((place.local, first, place.span)));
            }
            if param.mode == Mode::Shared {
                let deep = folded_at
                    .iter()
                    .find_map(|&(i, e)| (i == index).then_some(e));
                if deep.is_some() && arg.field.is_none() {
                    return Err("general: operand touches a root reserved by the same call".into());
                }
                shared.push((*arg, deep));
            }
        }
        for (arg, deep) in shared {
            held.push(self.open_reserved(arg, BorrowKind::Shared, deep)?);
        }
        Ok(None)
    }

    /// 被消费的表达式（括号透明）若是移动专属的成员或元素，即部分移出：根为跟踪槽的纯字段链或纯
    /// 元素链投影为一次被拒绝的分量移出；其余形状（临时值根、借用形参与借用局部根、字段与元素
    /// 混合的链、读取跟踪值或含 Nothing 的下标）属于范围外。返回是否投影了分量移出：被拒绝的
    /// 移出视为未发生，调用方不再求值该表达式（链上只有根名称与不读跟踪值的下标）。
    pub(super) fn reject_component_move(&mut self, expr: ExpressionId) -> Result<bool, String> {
        let current = self.ungroup(expr)?;
        if !self.component(current)? {
            return Ok(false);
        }
        // 循环内同样投影（SPEC-1009）：分量移出可达即在首轮被拒绝，内核的循环报告次序（SPEC-0978）
        // 首轮有拒绝时取首轮，与前端“首轮已有诊断时不报回边”一致。
        let Some((place, element)) = self.component_place(current)? else {
            return Err("general: moves a component of a value".into());
        };
        let tail = self.field_tail(Some(current), place.field)?;
        self.push(
            Op::MoveComponent {
                place,
                element,
                tail,
            },
            place.span,
        );
        Ok(true)
    }

    /// `borrow val` 初值为移动专属元素下标（`borrow val l0 = xs[0]`）：前端在 `check_borrow_binding`
    /// 中以 `ExpressionUse::Read` 检查初值，因此先按共享读取检查根的可用性（L0131）及与独占借用
    /// 的冲突（L0135），不与共享借用（如 `for (item in xs)`）冲突，随后报元素移出（L0136）。
    /// 投影先在元素区间对根做共享读取，再借不可变代理槽发出 `Op::MoveComponent { element: true }`：
    /// 根不可用时优先报根名；独占冲突与代理槽的移出错误同区间，按 `place.local < proxy` 先报冲突。
    /// 仅有共享借用时读取通过，由代理槽报 `MOVE_ELEMENT`（L0136）。
    pub(super) fn reject_borrow_element_move(
        &mut self,
        expr: ExpressionId,
    ) -> Result<bool, String> {
        let current = self.ungroup(expr)?;
        if !self.component(current)? {
            return Ok(false);
        }
        let Some((place, true)) = self.component_place(current)? else {
            return Err("general: moves a component of a value".into());
        };
        self.read_root(place);
        let proxy = self.shared_proxy(current)?;
        self.push(
            Op::MoveComponent {
                tail: Box::default(),
                place: Argument {
                    local: proxy,
                    span: place.span,
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
                element: true,
            },
            place.span,
        );
        Ok(true)
    }

    /// 表达式是否为移动专属的成员或元素。
    fn component(&self, expr: ExpressionId) -> Result<bool, String> {
        if !matches!(
            self.src.expression(expr)?.payload(),
            Expression::Member { .. } | Expression::Index { .. }
        ) {
            return Ok(false);
        }
        // 无参枚举变体（`E.A`）用成员语法引用一个新值，不是某个根的分量，消费它不构成部分移动。
        if let Expression::Member { name_span, .. } = self.src.expression(expr)?.payload()
            && self.enum_variant(*name_span)
        {
            return Ok(false);
        }
        let ty = self
            .src
            .typed
            .expression_type(self.src.id(expr))
            .ok_or("general: unresolved component type")?;
        Ok(self.class_of(ty)? != TypeClass::Copyable)
    }

    /// 成员名是否唯一解析到枚举变体符号（变体可能声明在其他源码单元）。
    fn enum_variant(&self, name: SourceSpan) -> bool {
        let [reference] = self.src.names.references_at(self.src.unit, name) else {
            return false;
        };
        let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
            return false;
        };
        self.src.names.source_units()[symbol.source_unit().index()]
            .resolution()
            .symbols()
            .get(symbol.symbol().index())
            .is_some_and(|s| s.kind() == SymbolKind::EnumVariant)
    }

    /// 分量的 place 与是否为元素。诊断区间与前端相同：字段取最外层成员名，元素取整个下标表达式。
    /// 元素链另记根名，供根不可用诊断使用。字段链只标出一级字段的身份供冲突判定。
    fn component_place(&mut self, expr: ExpressionId) -> Result<Option<(Argument, bool)>, String> {
        let node = self.src.expression(expr)?;
        let (element, span) = match node.payload() {
            Expression::Member { name_span, .. } => (false, bytes(*name_span)),
            _ => (true, bytes(node.span())),
        };
        let mut current = expr;
        // 元素链上任一层带括号时，前端把 L0131 标在根名、L0136 标在整个下标表达式，起点不同。
        let mut grouped_root = false;
        let mut enum_receiver = false;
        loop {
            current = match self.src.expression(current)?.payload() {
                Expression::Member { receiver, .. }
                    if !element
                        && self
                            .src
                            .typed
                            .aggregate_projection(self.src.id(current))
                            .is_some_and(|p| p.kind() == UnitAggregateProjectionKind::Field) =>
                {
                    enum_receiver |= self.is_enum_receiver(*receiver);
                    self.ungroup(*receiver)?
                }
                Expression::Index { receiver, index }
                    if element && !self.touches(*index)? && !self.has_nothing(*index)? =>
                {
                    let next = self.ungroup(*receiver)?;
                    grouped_root |= next != *receiver;
                    next
                }
                Expression::Name => break,
                _ => return Ok(None),
            };
        }
        if grouped_root {
            return Ok(None);
        }
        let Some(Val::Place(local, name)) = self.name(current)? else {
            return Ok(None);
        };
        if enum_receiver && !self.shared_only.contains(&local) {
            return Ok(None);
        }
        let field: Option<FieldPlace> = if element {
            None
        } else {
            self.first_field(expr)?
        };
        Ok(Some((
            Argument {
                local,
                span,
                field,
                element: None,
                receiver: false,
                name: element.then_some(name),
            },
            element,
        )))
    }

    /// `SPEC-0935` 消费式 `when` 允许在变体分支内移出 `MoveOnly` 枚举的 payload 字段；
    /// 专用初值投影之外的枚举成员移出保持原范围外边界；同一调用的共享保留仍由 `push` 检查。
    fn is_enum_receiver(&self, expr: ExpressionId) -> bool {
        let typed = self.src.typed;
        let Some(ty) = typed.expression_type(self.src.id(expr)) else {
            return false;
        };
        match typed.types().get(ty) {
            Some(UnitTypeKind::EnumCase { .. }) => true,
            Some(UnitTypeKind::Nominal { declaration, .. }) => typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| nominal.kind() == NominalKind::EnumClass),
            _ => false,
        }
    }
}
