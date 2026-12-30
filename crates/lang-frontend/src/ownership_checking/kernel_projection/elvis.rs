//! Elvis `left ?: right`（剩余分组 4，Guide 09“共同求值、证明与 owner 原则”）。null 判别只读取左操作数；
//! 非空边提取（移动专属整体移出，Copyable 复制），null 边求值右操作数并交出结果。

use super::{Builder, Val};
use crate::{
    ast::ExpressionId,
    parser::Expression,
    type_checking::{Copyability, UnitTypeId, UnitTypeKind},
};
use lang_frontend_kernel::input::{Edge, Op, TypeClass};

impl Builder<'_> {
    /// 投影 Elvis。结果 Copyable 时两侧均按读取/复制投影（不消费借用局部或借用形参，SPEC-1121）；
    /// 结果移动专属时右侧总是移出（SPEC-1561）；左侧只接受前端 `elvis_selection` 建立了移出的形状
    /// （移动专属、无闭包存储的具名 nullable 局部）或不触及移动专属跟踪值的临时值，其余报告范围外。
    /// 含函数值或类型参数的类型前端仍按读取检查右侧，同样报告范围外。
    pub(super) fn elvis(
        &mut self,
        expr: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
    ) -> Result<(), String> {
        // 借用调用结果由调用投影报告范围外；`?` 传播出口由 `abandon_pending` 处理。
        let result = self
            .src
            .typed
            .expression_type(self.src.id(expr))
            .ok_or("general: unresolved elvis type")?;
        if self.src.typed.copyability(result) == Copyability::Copyable {
            self.read_expr(left)?;
            let (non_null, null, join) = (self.block(), self.block(), self.block());
            self.finish(Edge::Branch(non_null, null));
            self.current = non_null;
            self.finish(Edge::Goto(join));
            self.current = null;
            self.expression_statement(right)?;
            self.finish(Edge::Goto(join));
            self.current = join;
            return Ok(());
        }
        if !self.selected_move_only_elvis(left)?
            && (self.touches_moved(left)?
                || (self.closure_storage(result) || self.src.typed.mentions_type_parameter(result))
                    && self.touches_moved(right)?)
        {
            return Err("general: elvis outside the frontend's selection".into());
        }
        let selected = if self.reject_component_move(left)? {
            Val::Other
        } else {
            self.value(left)?
        };
        let (non_null, null, join) = (self.block(), self.block(), self.block());
        self.finish(Edge::Branch(non_null, null));
        self.current = non_null;
        match selected {
            Val::Place(local, span) => self.push(Op::Move(local), span),
            Val::Borrowed => return Err("general: consumes a borrowed parameter".into()),
            Val::Loan(..) => return Err("general: consumes a borrow local".into()),
            Val::Other => {}
        }
        self.finish(Edge::Goto(join));
        self.current = null;
        self.result_value(right)?;
        self.finish(Edge::Goto(join));
        self.current = join;
        Ok(())
    }

    /// 移动专属结果下前端 `elvis_selection` 是否按 Guide 建立了提取：左侧（括号透明）是移动专属、
    /// 无闭包存储的具名跟踪局部。
    fn selected_move_only_elvis(&self, left: ExpressionId) -> Result<bool, String> {
        let typed = self.src.typed;
        let left = self.ungroup(left)?;
        if !matches!(self.src.expression(left)?.payload(), Expression::Name) {
            return Ok(false);
        }
        let Some(Val::Place(..)) = self.name(left)? else {
            return Ok(false);
        };
        let Some(ty) = typed.expression_type(self.src.id(left)) else {
            return Ok(false);
        };
        // 结果移动专属时左局部必然移动专属（类型相同），只需排除闭包存储。
        Ok(!self.closure_storage(ty))
    }

    /// 类型（含 nullable、泛型实参、字段与枚举载荷）中是否存放函数值；同前端 `type_has_closure_storage`。
    pub(super) fn closure_storage(&self, root: UnitTypeId) -> bool {
        let typed = self.src.typed;
        let mut pending = vec![root];
        let mut visited = std::collections::BTreeSet::new();
        while let Some(ty) = pending.pop() {
            if !visited.insert(ty) {
                continue;
            }
            match typed.types().get(ty) {
                Some(UnitTypeKind::Function { .. }) => return true,
                Some(UnitTypeKind::Nullable(inner) | UnitTypeKind::StaticSelf(inner)) => {
                    pending.push(*inner)
                }
                Some(UnitTypeKind::EnumCase { root, .. }) => pending.push(*root),
                Some(UnitTypeKind::Intrinsic { arguments, .. }) => pending.extend(arguments),
                Some(UnitTypeKind::Nominal {
                    declaration,
                    arguments,
                }) => {
                    pending.extend(arguments);
                    if let Some(nominal) = typed
                        .signatures()
                        .declaration(*declaration)
                        .and_then(|declaration| declaration.nominal())
                    {
                        pending.extend(nominal.fields().iter().map(|field| field.ty()));
                        pending.extend(
                            nominal
                                .enum_cases()
                                .iter()
                                .flat_map(|case| case.payloads().iter().map(|field| field.ty())),
                        );
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// 子树中是否出现移动专属的跟踪槽、借用形参或借用局部（Copyable 跟踪槽的移出是复制）。
    pub(super) fn touches_moved(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if span.start() <= inner.start()
                && inner.end() <= span.end()
                && match self.name(id)? {
                    Some(Val::Place(local, _)) => {
                        self.types[self.locals[local].ty] != TypeClass::Copyable
                    }
                    Some(Val::Borrowed | Val::Loan(..)) => true,
                    _ => false,
                }
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
