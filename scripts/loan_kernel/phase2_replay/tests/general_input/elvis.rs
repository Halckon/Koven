//! Elvis `left ?: right`（剩余分组 4，Guide 09“共同求值、证明与 owner 原则”）。null 判别只读取左操作数；
//! 非空边提取（移动专属整体移出，Copyable 复制），null 边求值右操作数并交出结果。

use super::{Builder, Val};
use koven_offline_kernel::input::{Edge, Op, TypeClass};
use lang_frontend::{
    ast::ExpressionId,
    parser::Expression,
    type_checking::{Copyability, UnitTypeId, UnitTypeKind},
};

impl Builder<'_> {
    /// 投影 Elvis。只接受前端 `elvis_selection` 建立了移出的形状（结果 Copyable，或左侧是移动专属、
    /// 无闭包存储的具名 nullable 局部）；其余形状前端两侧都按读取检查，触及移动专属跟踪值时报告
    /// 范围外（按 Guide 消费右侧会比前端更严）。
    pub(super) fn elvis(
        &mut self,
        expr: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
    ) -> Result<(), String> {
        // 与值位置的 `if`/`when` 相同，臂内的 `?` 传播出口未建模（保守边界：直接写在右侧的 `?` 由
        // `value` 照常投影，嵌套在控制表达式臂内的形状前端本身报内部错误，无法对照）。借用调用
        // 结果由调用投影报告范围外。
        if self.propagates(expr)? {
            return Err("general: propagation exit".into());
        }
        if !self.selected_elvis(expr, left)?
            && (self.touches_moved(left)? || self.touches_moved(right)?)
        {
            return Err("general: elvis outside the frontend's selection".into());
        }
        self.reject_component_move(left)?;
        let selected = self.value(left)?;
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

    /// 前端 `elvis_selection` 是否按 Guide 建立了提取：结果 Copyable，或左侧（括号透明）是移动专属、
    /// 无闭包存储的具名跟踪局部。
    fn selected_elvis(&self, expr: ExpressionId, left: ExpressionId) -> Result<bool, String> {
        let typed = self.src.typed;
        let result = typed
            .expression_type(self.src.id(expr))
            .ok_or("general: unresolved elvis type")?;
        if typed.copyability(result) == Copyability::Copyable {
            return Ok(true);
        }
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
    fn closure_storage(&self, root: UnitTypeId) -> bool {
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
