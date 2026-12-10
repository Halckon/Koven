//! 构造、直接移交、可选单层 if/while 与具名返回；所有根均为同一名义结果类型。
use super::Source;
use crate::host::{bytes, function, type_class, with_source};
use koven_offline_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement as Step, TypeClass,
};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{ScopeKind, UnitSymbolId},
    parser::{Expression, Statement},
    source::Span as SourceSpan,
    type_checking::{BuiltinType, CallableResultSource, ParameterMode, UnitTypeId},
};

struct Slots {
    symbols: Vec<UnitSymbolId>,
    ty: UnitTypeId,
}

impl Slots {
    fn lookup(
        &self,
        facts: &Source<'_>,
        expr: ExpressionId,
        visible: usize,
    ) -> Result<usize, String> {
        let src = facts.named_symbol(expr)?;
        self.symbols[..visible]
            .iter()
            .position(|s| *s == src)
            .filter(|_| facts.typed.expression_type(facts.id(expr)) == Some(self.ty))
            .ok_or_else(|| "expected a visible local of the exact owned result type".into())
    }

    fn declare(
        &mut self,
        facts: &Source<'_>,
        id: StatementId,
        arm: Option<(ScopeKind, SourceSpan)>,
        steps: &mut Vec<Step>,
    ) -> Result<(), String> {
        let (symbol, mutable, init) = facts.binding(id)?;
        if mutable {
            return Err("expected an immutable owning local".into());
        }
        let target = self.symbols.len();
        if facts.typed.symbol_type(symbol) != Some(self.ty) {
            return Err("expected a local of the caller's exact result type".into());
        }
        if let Some((kind, span)) = arm {
            let resolution = facts.names.source_units()[facts.unit.index()].resolution();
            let decl = &resolution.symbols()[symbol.symbol().index()];
            let scope = &resolution.scopes()[decl.scope().index()];
            if scope.kind() != kind || scope.span() != Some(span) {
                return Err("local declaration is outside the projected lexical scope".into());
            }
            steps.push(Step {
                op: Op::StorageLive(target),
                span: bytes(decl.span()),
            });
        }
        let expr = facts.expression(init)?;
        let op = if matches!(expr.payload(), Expression::Name) {
            Op::Transfer {
                from: self.lookup(facts, init, target)?,
                to: target,
            }
        } else {
            let (ty, _, print) = facts.int_root_constructor(init)?;
            if ty != self.ty {
                return Err("constructor differs from the local type".into());
            }
            // 移动宿主不重放析构打印；当前纯移动类型无成员，这里显式拒绝以防范围放宽后被静默丢弃。
            if print.is_some() {
                return Err("move replay cannot retain deinit prints".into());
            }
            Op::Init(target)
        };
        steps.push(Step {
            op,
            span: bytes(expr.span()),
        });
        self.symbols.push(symbol);
        Ok(())
    }
}

struct Control {
    condition: ExpressionId,
    body: StatementId,
    repeats: bool,
}

impl Control {
    fn from_statement(facts: &Source<'_>, id: StatementId) -> Result<Self, String> {
        match facts.statement(id)?.payload() {
            Statement::While {
                condition, body, ..
            } => Ok(Self {
                condition: *condition,
                body: *body,
                repeats: true,
            }),
            Statement::Expression { expression } => {
                match facts.expression(*expression)?.payload() {
                    Expression::If {
                        condition,
                        then_branch,
                        else_branch: None,
                        ..
                    } => Ok(Self {
                        condition: *condition,
                        body: *then_branch,
                        repeats: false,
                    }),
                    _ => Err("expected one if without else or one while".into()),
                }
            }
            _ => Err("expected a control statement before return".into()),
        }
    }

    fn blocks(
        &self,
        facts: &Source<'_>,
        source: &str,
        guard: UnitSymbolId,
        slots: &mut Slots,
        prefix: Vec<Step>,
    ) -> Result<Vec<Block>, String> {
        if facts.named_symbol(self.condition)? != guard
            || facts.typed.expression_type(facts.id(self.condition))
                != Some(facts.builtin(BuiltinType::Boolean)?)
        {
            return Err("condition must be the caller's Boolean parameter".into());
        }
        let body = facts.statement(self.body)?;
        let (kind, statements) = match (self.repeats, body.payload()) {
            (true, Statement::Block { elements }) => (ScopeKind::Block, elements),
            (false, Statement::ControlBody { elements }) => (ScopeKind::ControlBody, elements),
            _ => return Err("expected an explicit lexical control body".into()),
        };
        let span = body.span();
        let spelling = source
            .as_bytes()
            .get(span.start()..span.end())
            .ok_or("invalid control body span")?;
        if !spelling.starts_with(b"{") || !spelling.ends_with(b"}") {
            return Err("expected a braced control body".into());
        }
        let close = Span {
            start: span.end() - 1,
            end: span.end(),
        };
        let condition = bytes(facts.expression(self.condition)?.span());
        let first = slots.symbols.len();
        let mut steps = vec![];
        for &stmt in statements {
            slots.declare(facts, stmt, Some((kind, span)), &mut steps)?;
        }
        // 只有这层所声明的槽在此关闭。循环下一轮重新打开同一批静态槽。
        for local in (first..slots.symbols.len()).rev() {
            steps.push(Step {
                op: Op::StorageDead(local),
                span: close,
            });
        }
        Ok(vec![
            Block {
                statements: prefix,
                edge: Edge::Goto(1),
                span: Span {
                    start: condition.start,
                    end: condition.start,
                },
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: condition,
            },
            Block {
                statements: steps,
                edge: Edge::Goto(if self.repeats { 1 } else { 3 }),
                span: close,
            },
        ])
    }
}

pub(in super::super) fn project_moves(source: &str, function_name: &str) -> Result<Input, String> {
    with_source(source, |ast, names, typed| {
        let decl = function(names, function_name)?;
        let facts = Source {
            ast,
            names,
            typed,
            unit: decl.source_unit(),
        };
        let sig = typed
            .signatures()
            .declaration(decl.id())
            .and_then(|s| s.callable())
            .ok_or("missing caller signature")?;
        if sig.result_source() != CallableResultSource::Owned {
            return Err("expected an owned return".into());
        }
        let class = type_class(typed, sig.return_type())?;
        if class != TypeClass::PureMoveOnly {
            return Err("expected a pure move-only result".into());
        }
        let body = facts.function_body(decl.id(), sig.parameters().len())?;
        let (&ret, before) = body.split_last().ok_or("expected a final return")?;
        let (declarations, control) = match sig.parameters() {
            [] => (before, None),
            [formal]
                if formal.mode() == ParameterMode::Borrow
                    && formal.ty() == facts.builtin(BuiltinType::Boolean)? =>
            {
                let guard = formal.symbol().ok_or("missing Boolean parameter binding")?;
                let (&id, decls) = before
                    .split_last()
                    .ok_or("expected a guard before return")?;
                (decls, Some((Control::from_statement(&facts, id)?, guard)))
            }
            _ => return Err("expected zero parameters or one Boolean guard".into()),
        };
        let mut slots = Slots {
            symbols: vec![],
            ty: sig.return_type(),
        };
        let mut prefix = vec![];
        for &id in declarations {
            slots.declare(&facts, id, None, &mut prefix)?;
        }
        let outer_count = slots.symbols.len();
        let Expression::Return {
            value: Some(value), ..
        } = facts.expression(facts.expr_statement(ret)?)?.payload()
        else {
            return Err("expected an explicit return of a local".into());
        };
        let returned = Step {
            op: Op::Move(slots.lookup(&facts, *value, outer_count)?),
            span: bytes(facts.expression(*value)?.span()),
        };
        let (mut blocks, mut last) = match control {
            Some((arm, guard)) => (
                arm.blocks(&facts, source, guard, &mut slots, prefix)?,
                vec![],
            ),
            None => (vec![], prefix),
        };
        last.push(returned);
        blocks.push(Block {
            statements: last,
            edge: Edge::Return,
            span: bytes(facts.statement(ret)?.span()),
        });
        let locals = (0..slots.symbols.len())
            .map(|i| Local {
                ty: 0,
                mutable: false,
                scoped: i >= outer_count,
                root: Root::Owned,
            })
            .collect();
        Ok(Input {
            source_len: source.len(),
            types: vec![class],
            locals,
            callees: vec![],
            entry: 0,
            blocks,
        })
    })
}
