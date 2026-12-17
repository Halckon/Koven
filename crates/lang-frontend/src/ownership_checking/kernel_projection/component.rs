//! 分量移出（剩余分组 6）。Guide 08、12 禁止部分移动：被消费的表达式若是移动专属的字段或元素，
//! 投影为内核的 `Op::MoveComponent`，由内核按借用冲突、根可用性、分量与根的种类给出拒绝。
use super::source::bytes;
use super::{Builder, Val};
use crate::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitReferenceTarget},
    parser::Expression,
    source::Span as SourceSpan,
    type_checking::{
        Copyability, NominalKind, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitTypeId, UnitTypeKind,
    },
};
use lang_frontend_kernel::input::{Argument, FieldPlace, Op, Root, TypeClass};

impl Builder<'_> {
    /// SPEC-0935: taking the active, direct MoveOnly case payload consumes its
    /// entire owned carrier. Only exact `val` initializers outside loops use
    /// this path; the caller initializes the destination normally.
    pub(super) fn move_case_initializer(
        &mut self,
        expr: ExpressionId,
        destination: UnitTypeId,
    ) -> Result<bool, String> {
        let Expression::Member {
            receiver,
            name_span,
            safe: false,
            ..
        } = *self.src.expression(expr)?.payload()
        else {
            return Ok(false);
        };
        if self.within_loop()
            || !matches!(self.src.expression(receiver)?.payload(), Expression::Name)
        {
            return Ok(false);
        }
        let Some(Val::Place(local, _)) = self.name(receiver)? else {
            return Ok(false);
        };
        let typed = self.src.typed;
        let slot = &self.locals[local];
        let expression = self.src.id(expr);
        let receiver = self.src.id(receiver);
        let Some(projection) = typed.aggregate_projection(expression) else {
            return Ok(false);
        };
        if slot.root != Root::Owned
            || projection.kind() != UnitAggregateProjectionKind::Field
            || projection.expression() != expression
            || projection.receiver() != UnitAggregateProjectionReceiver::Expression(receiver)
            || projection.ty() != destination
            || typed.expression_type(expression) != Some(destination)
            || typed.copyability(destination) != Copyability::MoveOnly
        {
            return Ok(false);
        }
        let Some(UnitTypeKind::EnumCase { root, case }) = typed
            .expression_type(receiver)
            .and_then(|ty| typed.types().get(ty))
        else {
            return Ok(false);
        };
        if *root != self.type_ids[slot.ty] || typed.copyability(*root) != Copyability::MoveOnly {
            return Ok(false);
        }
        let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(*root) else {
            return Ok(false);
        };
        let Some(nominal) = typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
        else {
            return Ok(false);
        };
        if nominal.kind() != NominalKind::EnumClass
            || !nominal.enum_cases().iter().any(|variant| {
                variant.type_symbol() == *case
                    && variant
                        .payloads()
                        .iter()
                        .any(|field| field.symbol() == projection.field())
            })
        {
            return Ok(false);
        }
        // The shadow checks the carrier's whole-root availability and loans;
        // its CFG already places the operation on the initializer's edge.
        self.push(Op::Move(local), bytes(name_span));
        Ok(true)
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
        self.push(Op::MoveComponent { place, element }, place.span);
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
    /// 字段链只标出一级字段的身份供冲突判定。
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
        let Some(Val::Place(local, _)) = self.name(current)? else {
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
                receiver: false,
                name: None,
            },
            element,
        )))
    }

    /// `SPEC-0935` 消费式 `when` 允许在变体分支内移出 `MoveOnly` 枚举的 payload 字段；
    /// 影子内核尚未建模该规则，遇到枚举或变体精化 receiver 的成员移出直接划为范围外。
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
