//! 只读 `borrow var` 游标（SPEC-1381）：声明投影为整根 `BorrowOpen`，换绑投影为 `BorrowRebind`。
//!
//! 来源一律折算到整根，由内核判定换绑是否同根。以未跟踪的借用形参或 Copyable 局部为根时，内核没有
//! 对应槽位，为每个这样的根建一个不可变代理槽，否则不同根会被静默接受。receiver 级的根报告范围外。
use super::borrow_local::Loan;
use super::source::bytes;
use super::{Builder, Val};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{Expression, Item, NameMarker, Statement, VariableKind},
};
use lang_frontend_kernel::input::{Argument, BorrowId, BorrowKind, LocalId, Op, Span};

/// 游标持有的附加事实。
pub(super) struct CursorLoan {
    /// 根没有跟踪槽时，代理槽所代表的根符号。
    proxied: Option<UnitSymbolId>,
}

/// 归一到根的游标来源。
struct CursorSource {
    local: LocalId,
    parent: Option<BorrowId>,
    proxied: Option<UnitSymbolId>,
}

impl Builder<'_> {
    pub(super) fn declare_cursor(
        &mut self,
        symbol: UnitSymbolId,
        initializer: ExpressionId,
        marker: Span,
        span: Span,
    ) -> Result<(), String> {
        let source = self.cursor_source(symbol, initializer)?;
        let borrow = self.loans.len();
        self.loans.push(Loan {
            symbol: Some(symbol),
            root: source.local,
            parent: source.parent,
            scope: self.scopes.len() - 1,
            open: true,
            field: None,
            deep: None,
            closure: None,
            cursor: Some(CursorLoan {
                proxied: source.proxied,
            }),
        });
        let at = self.cursor_read_span(initializer)?;
        let source = Self::cursor_argument(source.local, at, Some(marker));
        self.push(
            Op::BorrowOpen {
                borrow,
                source,
                tail: Box::default(),
                kind: BorrowKind::Shared,
            },
            span,
        );
        Ok(())
    }

    /// 普通赋值的目标是游标时投影换绑；返回是否已处理。
    pub(super) fn rebind_cursor(
        &mut self,
        target: ExpressionId,
        value: ExpressionId,
        span: Span,
    ) -> Result<bool, String> {
        let Some(Val::Loan(borrow, _)) = self.name(self.ungroup(target)?)? else {
            return Ok(false);
        };
        let loan = &self.loans[borrow];
        let (Some(symbol), true, root) = (loan.symbol, loan.cursor.is_some(), loan.root) else {
            return Ok(false);
        };
        let source = self.cursor_source(symbol, value)?;
        // 前端的不同根诊断指向整个来源，来源不可用则指向实际读取的名称。
        let at = if source.local == root {
            self.cursor_read_span(value)?
        } else {
            bytes(self.src.expression(value)?.span())
        };
        let source = Self::cursor_argument(source.local, at, None);
        self.push(Op::BorrowRebind { borrow, source }, span);
        Ok(true)
    }

    fn cursor_argument(local: LocalId, span: Span, name: Option<Span>) -> Argument {
        Argument {
            local,
            span,
            field: None,
            element: None,
            receiver: false,
            name,
        }
    }

    /// 来源的读取区间，与 `borrow val` 相同：借用调用取末尾，使调用内的冲突先报告。
    fn cursor_read_span(&self, source: ExpressionId) -> Result<Span, String> {
        let inner = self.ungroup(source)?;
        let node = self.src.expression(inner)?;
        if matches!(node.payload(), Expression::Call { .. }) {
            let end = bytes(node.span()).end;
            return Ok(Span {
                start: end - 1,
                end,
            });
        }
        self.return_read_span(inner)
    }

    /// 求值来源并归一到根。借用调用与声明 `borrow val` 时使用同一组准入条件。
    fn cursor_source(
        &mut self,
        symbol: UnitSymbolId,
        source: ExpressionId,
    ) -> Result<CursorSource, String> {
        let typed = self.src.typed;
        if typed.expression_type(self.src.id(source)) != typed.symbol_type(symbol) {
            return Err("general: borrow cursor needs a conversion".into());
        }
        let inner = self.ungroup(source)?;
        let is_call = matches!(
            self.src.expression(inner)?.payload(),
            Expression::Call { .. }
        );
        let chain = if is_call {
            self.borrow_local_call(inner)?
        } else {
            inner
        };
        // 来源形状先于求值确认，保证之后只发出一次读取。
        let Some(root) = self.chain_root(chain)? else {
            return Err("general: borrow cursor source".into());
        };
        if is_call {
            self.allowed_borrow_call = Some(inner);
        }
        let read = self.read_expr(source);
        self.allowed_borrow_call = None;
        read?;
        if is_call && let Some(calls) = &mut self.bound_borrow_calls {
            calls.push(inner);
        }
        Ok(match self.name(root)? {
            Some(Val::Place(local, _)) => CursorSource {
                local,
                parent: None,
                proxied: None,
            },
            Some(Val::Loan(parent, _)) => CursorSource {
                local: self.loans[parent].root,
                parent: Some(parent),
                proxied: self.loans[parent]
                    .cursor
                    .as_ref()
                    .and_then(|cursor| cursor.proxied),
            },
            Some(Val::Borrowed | Val::Other) => {
                let (root, name) = self.untracked_root(root)?;
                let known = self.loans.iter().find(|loan| {
                    loan.cursor
                        .as_ref()
                        .is_some_and(|cursor| cursor.proxied == Some(root))
                });
                let local = match known {
                    Some(loan) => loan.root,
                    None => self.shared_proxy(name)?,
                };
                CursorSource {
                    local,
                    parent: None,
                    proxied: Some(root),
                }
            }
            None => return Err("general: borrow cursor source".into()),
        })
    }

    /// 未跟踪来源的根符号：以未跟踪值为根的 `borrow val` 不建持有，须沿其初值继续归一。
    fn untracked_root(
        &self,
        mut name: ExpressionId,
    ) -> Result<(UnitSymbolId, ExpressionId), String> {
        loop {
            if !self.local_name(name)? {
                return Err("general: borrow cursor of an untracked value".into());
            }
            let symbol = self
                .symbol_of(name)?
                .ok_or("general: borrow cursor of an untracked value")?;
            let declared = self.src.ast.items().iter().find_map(|(_, node)| {
                let Item::Variable {
                    kind,
                    name: NameMarker::Present(span),
                    initializer,
                    ..
                } = node.payload()
                else {
                    return None;
                };
                (kind.borrow_marker().is_some()
                    && self.src.symbol_at(*span, SymbolKind::Variable) == Ok(symbol))
                .then_some(*initializer)
            });
            let Some(initializer) = declared else {
                return Ok((symbol, name));
            };
            let inner = self.ungroup(initializer)?;
            let chain = match self.src.expression(inner)?.payload() {
                Expression::Call { .. } => self.borrow_local_call(inner)?,
                _ => inner,
            };
            name = self
                .chain_root(chain)?
                .ok_or("general: borrow cursor source")?;
        }
    }

    /// 本块是否声明游标且不含 lambda；此时控制流语句整体算作一次使用，与前端
    /// `StraightLineBorrowUses` 的游标规则一致。
    pub(super) fn cursor_block(&self, elements: &[StatementId]) -> Result<Option<bool>, String> {
        let mut declares = false;
        for &id in elements {
            if let Statement::LocalVariable { declaration } = self.src.statement(id)?.payload() {
                declares |= matches!(
                    self.src.item(*declaration)?,
                    Item::Variable {
                        kind: VariableKind::BorrowVar(_),
                        ..
                    }
                );
            }
        }
        if !declares {
            return Ok(None);
        }
        for &id in elements {
            let span = self.src.statement(id)?.span();
            if self.src.ast.expressions().iter().any(|(_, node)| {
                matches!(node.payload(), Expression::Lambda { .. })
                    && span.start() <= node.span().start()
                    && node.span().end() <= span.end()
            }) {
                return Ok(Some(false));
            }
        }
        Ok(Some(true))
    }
}
