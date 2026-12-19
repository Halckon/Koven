//! 借用式 `for`（跨语句借用 P3，Guide 12 §37）：source 借用覆盖整个循环体与回边。
//!
//! 具名 owned source（跟踪槽或以它为根的字段链）在 source 求值后开启隐藏借用，在正常耗尽、
//! `break`（本轮作用域清理之后）与 `return`（返回值交付之后）结束；`continue` 保留它。
//! temporary source 由隐藏 owner 承接，没有别名，只需求值。元素与解构分量 binding 是本轮的
//! Borrow：移动专属的按借用形参处理，可读取、可作 Borrow 实参，交付或独占使用报告范围外；
//! source 借用已在整个循环体保护根，元素不需要单独的内核借用。
use super::{Builder, Val, borrow_local::Loan};
use crate::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::{BinaryOperator, Expression, NameMarker},
};
use lang_frontend_kernel::input::{Argument, BorrowId, Op, Span, TypeClass};

impl Builder<'_> {
    /// 把移动专属的循环 binding 登记为借用值。
    pub(super) fn borrow_elements(&mut self, names: &[NameMarker]) -> Result<(), String> {
        let resolution = self.src.names.source_units()[self.src.unit.index()].resolution();
        for marker in names {
            let NameMarker::Present(span) = marker else {
                continue;
            };
            // `_` 不引入名称，本轮无法使用它，也就没有需要检查的借用值。
            if self.text.get(span.start()..span.end()) == Some("_") {
                continue;
            }
            let Some(symbol) = resolution.symbols().iter().find(|s| s.span() == *span) else {
                return Err("general: unresolved binding".into());
            };
            let symbol = UnitSymbolId::new(self.src.unit, symbol.id());
            if self.move_only(symbol)?.is_some() {
                self.borrowed.push(symbol);
            }
        }
        Ok(())
    }

    /// 求值 source，并在需要时开启覆盖整个循环的隐藏借用。`at` 是 `for` 语句区间。
    pub(super) fn provider(
        &mut self,
        source: ExpressionId,
        at: Span,
    ) -> Result<Option<BorrowId>, String> {
        let inner = self.ungroup(source)?;
        if let Some(carrier) = self.carrier_source(inner)? {
            return self.carrier_provider(inner, carrier, at);
        }
        let root = match self.src.expression(inner)?.payload() {
            Expression::Name | Expression::Member { .. } => self.chain_root(inner)?,
            // 调用与（非 `?:`）二元运算交出新值，由隐藏 owner 承接，不与任何具名值别名。
            Expression::Call { .. } => None,
            Expression::Binary { operator, .. } if *operator != BinaryOperator::Elvis => None,
            // 控制表达式的各臂交出新值（剩余分组 4）。臂中触及移动专属跟踪值时，前端把来源当作在回边
            // 上重新求值（在臂内报 L0131），与只求值一次的 Guide 不符，报告范围外。
            Expression::If { .. } | Expression::When { .. } if !self.touches_moved(inner)? => None,
            _ => return Err("general: loop source shape".into()),
        };
        let Some(root) = root else {
            if matches!(
                self.src.expression(inner)?.payload(),
                Expression::Member { .. }
            ) {
                // 非字段成员（内建 size、Map 视图等）的来源关系未建模。
                return Err("general: loop source shape".into());
            }
            self.read_expr(source)?;
            return Ok(None);
        };
        // Copyable 来源（如 `IntRange`，也可以是移动专属根的字段 `c.rg`）是复制，前端不持有借用：
        // 按来源表达式的类型判定，按读取处理，循环体可写其根。
        let ty = self
            .src
            .typed
            .expression_type(self.src.id(inner))
            .ok_or("general: unresolved loop source type")?;
        let copied = self.class_of(ty)? == TypeClass::Copyable;
        match self.name(root)? {
            Some(Val::Place(..)) if copied => {
                self.read_expr(source)?;
                Ok(None)
            }
            Some(Val::Place(local, _)) => {
                let span = self.chain_span(inner)?;
                self.open_provider(local, inner, span, at).map(Some)
            }
            // 借用局部所在块含 `for`，不是直线块，它持有到作用域退出，覆盖整个循环。
            Some(Val::Loan(loan, use_at)) => {
                self.push(Op::BorrowUse(loan), use_at);
                Ok(None)
            }
            // Borrow/Inout 形参不可移动；其余名称不涉及跟踪槽。
            Some(Val::Borrowed | Val::Other) => Ok(None),
            None => Err("general: loop source shape".into()),
        }
    }

    /// carrier 调用作 source（`for (x in take(xs, 2))`、`xs.take(2)`）：先求值调用，再在来源字段链的
    /// 根（或一级字段）上开启覆盖整个循环的隐藏借用；来源是借用局部或派生 View 时沿用其持有。
    /// 来源不是名称或字段链（嵌套 carrier 等）报告范围外。
    fn carrier_provider(
        &mut self,
        call: ExpressionId,
        carrier: ExpressionId,
        at: Span,
    ) -> Result<Option<BorrowId>, String> {
        let root = self
            .chain_root(carrier)?
            .ok_or("general: carrier source shape")?;
        self.allowed_borrow_call = Some(call);
        let read = self.read_expr(call);
        self.allowed_borrow_call = None;
        read?;
        match self.name(root)? {
            Some(Val::Place(local, _)) => {
                // 结果在全部实参之后交出：区间取调用末尾，与借用局部的调用初值相同。
                let end = super::source::bytes(self.src.expression(call)?.span()).end;
                let span = Span {
                    start: end - 1,
                    end,
                };
                self.open_provider(local, carrier, span, at).map(Some)
            }
            Some(Val::Loan(loan, use_at)) => {
                self.push(Op::BorrowUse(loan), use_at);
                Ok(None)
            }
            Some(Val::Borrowed | Val::Other) => Ok(None),
            None => Err("general: loop source shape".into()),
        }
    }

    /// 在跟踪槽 `local`（`chain` 的一级字段）上开启 `for` 的隐藏 source 借用。
    fn open_provider(
        &mut self,
        local: lang_frontend_kernel::input::LocalId,
        chain: ExpressionId,
        span: Span,
        at: Span,
    ) -> Result<BorrowId, String> {
        let field = self.first_field(chain)?;
        let deep = self.folds_deeper(chain, field)?;
        let borrow = self.loans.len();
        self.loans.push(Loan {
            symbol: None,
            root: local,
            parent: None,
            scope: self.scopes.len() - 1,
            open: true,
            field,
            deep,
            closure: None,
        });
        let origin = super::source::bytes(self.src.expression(chain)?.span());
        let source = Argument {
            local,
            span,
            field,
            element: None,
            receiver: false,
            name: Some(origin),
        };
        self.push(
            Op::BorrowOpen {
                borrow,
                source,
                exclusive: false,
            },
            at,
        );
        Ok(borrow)
    }
}
