//! 从已完成的完整解构进入一次分支。逐路径输入和整图从同一快照独立构造。
pub(crate) mod output;
pub(crate) mod sink;
use super::{Input, Replay, ResolvedValue, Span, bytes, message, with_source};
use lang_frontend::{
    ast::StatementId,
    parser::{Expression, Statement},
    type_checking::{BuiltinType, ParameterMode, UnitCallableSignature},
};
use lang_frontend_kernel::input::{
    self, Argument, Block, Edge, Local, Mode, Op, Parameter, Root, Statement as Step, TypeClass,
};

pub(crate) struct Projection {
    pub(crate) graph: input::Input,
    pub(crate) paths: [Input; 2],
    pub(crate) origins: Vec<Span>,
}

fn arm<'a>(
    replay: &'a Replay<'_>,
    id: &'a StatementId,
) -> Result<(&'a [StatementId], Span), String> {
    let node = replay.ast.statements().get(*id).map_err(message)?;
    let statements = match node.payload() {
        Statement::ControlBody { elements } => elements.as_slice(),
        _ => std::slice::from_ref(id),
    };
    Ok((statements, bytes(node.span())))
}

struct Part<'a> {
    statements: &'a [StatementId],
    span: Span,
    edge: Edge,
}

// 只识别末尾无值返回。其余语句仍须通过交付检查，不能截断并忽略后续源码。
fn part<'a>(
    replay: &Replay<'_>,
    (statements, span): (&'a [StatementId], Span),
    edge: Edge,
) -> Result<Part<'a>, String> {
    let mut part = Part {
        statements,
        span,
        edge,
    };
    let Some((&last, prefix)) = statements.split_last() else {
        return Ok(part);
    };
    let statement = replay.ast.statements().get(last).map_err(message)?;
    if let Statement::Expression { expression } = statement.payload()
        && let Expression::Return {
            keyword_span,
            value: None,
        } = replay
            .ast
            .expressions()
            .get(*expression)
            .map_err(message)?
            .payload()
    {
        part.statements = prefix;
        part.span = bytes(*keyword_span);
        part.edge = Edge::Return;
    } else if matches!(part.edge, Edge::Return) {
        let end = bytes(statement.span()).end;
        part.span = Span { start: end, end };
    }
    Ok(part)
}

pub(crate) fn from_source(source: &str, selected: &str) -> Result<Projection, String> {
    with_source(source, |ast, names, typed| {
        let (replay, signature, body) = Replay::open_body(ast, names, typed, selected)?;
        with_calls(&replay, signature, body, source.len(), |_, _| Ok(()))
    })
}

// 各入口在同一轮 Phase 2 快照内组合调用方、被调方和输出证据。
fn with_calls(
    replay: &Replay<'_>,
    signature: &UnitCallableSignature,
    body: &[StatementId],
    source_len: usize,
    mut record: impl FnMut(&Replay<'_>, &[ResolvedValue<'_>]) -> Result<(), String>,
) -> Result<Projection, String> {
    let (ast, typed) = (replay.ast, replay.typed);
    let [guard] = signature.parameters() else {
        return Err("expected one Boolean guard".into());
    };
    let [first, branch, tail @ ..] = body else {
        return Err("expected a split followed by one branch".into());
    };
    let split = replay.split(*first, source_len)?;
    let [left, right] = split.components else {
        return Err("expected two split fields".into());
    };
    if split.origins.len() != 2
        || split.input.copy
        || left.ty() != right.ty()
        || split
            .input
            .fields
            .iter()
            .any(|(_, ty)| *ty != TypeClass::LexicalResource)
    {
        return Err("expected direct construction of two same-type lexical resources".into());
    }
    let Statement::Expression { expression } =
        ast.statements().get(*branch).map_err(message)?.payload()
    else {
        return Err("expected a branch statement".into());
    };
    let node = ast.expressions().get(*expression).map_err(message)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch,
        ..
    } = node.payload()
    else {
        return Err("expected one if".into());
    };
    if guard.mode() != ParameterMode::Borrow
        || Some(guard.ty()) != typed.types().builtin(BuiltinType::Boolean)
        || Some(replay.name(*condition)?) != guard.symbol()
    {
        return Err("condition must be the Boolean parameter".into());
    }

    let end = bytes(node.span()).end;
    let at_join = Span { start: end, end };
    let yes = arm(replay, then_branch)?;
    let no = match else_branch {
        Some(id) => arm(replay, id)?,
        None => (&[][..], at_join),
    };
    let yes = part(replay, yes, Edge::Goto(3))?;
    let no = part(replay, no, Edge::Goto(3))?;
    if matches!(yes.edge, Edge::Return) && matches!(no.edge, Edge::Return) {
        return Err("expected at least one arm to reach the suffix".into());
    }
    let tail = part(replay, (tail, at_join), Edge::Return)?;
    let condition = bytes(ast.expressions().get(*condition).map_err(message)?.span());
    project(replay, split, condition, [yes, no, tail], &mut record)
}

fn project(
    replay: &Replay<'_>,
    split: super::Split<'_>,
    condition: Span,
    parts: [Part<'_>; 3],
    record: &mut impl FnMut(&Replay<'_>, &[ResolvedValue<'_>]) -> Result<(), String>,
) -> Result<Projection, String> {
    let source_len = split.input.source_len;
    // Init 只登记解构成功时已有的持有者。按绑定次序编号，位置回指原字段的构造实参。
    let bindings = &split.input.bindings;
    let initial = bindings
        .iter()
        .enumerate()
        .map(|(local, &field)| Step {
            op: Op::Init(local),
            span: split.origins[field],
        })
        .collect();
    let mut blocks = vec![Block {
        statements: initial,
        edge: Edge::Branch(1, 2),
        span: condition,
    }];
    let mut callees = Vec::new();
    let mut paths = std::array::from_fn(|_| Input {
        source_len,
        prior_handoff: None,
        initializer: split.input.initializer,
        copy: false,
        fields: split.input.fields.clone(),
        bindings: bindings.clone(),
        uses: vec![],
    });
    let continues = parts
        .each_ref()
        .map(|part| matches!(part.edge, Edge::Goto(_)));
    for (index, part) in parts.into_iter().enumerate() {
        let mut block = Block {
            statements: vec![],
            edge: part.edge,
            span: part.span,
        };
        match part.statements {
            [] => {}
            [id] => {
                let args = replay.statement_values(*id)?;
                if !(1..=2).contains(&args.len()) {
                    return Err("expected one or two binding handoffs".into());
                }
                // 每个调用点单独登记同型 Own 签名。图按求值顺序编号，
                // 路径中的 usage 仍指向具名实参实际选中的形参。
                record(replay, &args)?;
                let callee = callees.len();
                callees.push(vec![
                    Parameter {
                        ty: 0,
                        mode: Mode::Own
                    };
                    args.len()
                ]);
                let mut arguments = Vec::with_capacity(args.len());
                for arg in &args {
                    let usage = split.project(replay, arg)?;
                    let local = bindings
                        .iter()
                        .position(|&field| Some(field) == usage.field)
                        .ok_or("expected a split binding")?;
                    arguments.push(Argument {
                        local,
                        span: usage.span,
                        field: None,
                        element: None,
                        receiver: false,
                        name: None,
                    });
                    for (path, input) in paths.iter_mut().enumerate() {
                        if index == path || (index == 2 && continues[path]) {
                            input.uses.push(usage);
                        }
                    }
                }
                block.statements.push(Step {
                    op: Op::CallUnit {
                        reserved_receiver: false,
                        callee,
                        arguments,
                    },
                    span: bytes(replay.ast.statements().get(*id).map_err(message)?.span()),
                });
            }
            _ => return Err("expected at most one call per arm and at the join".into()),
        }
        blocks.push(block);
    }
    Ok(Projection {
        graph: input::Input {
            source_len,
            types: vec![TypeClass::LexicalResource],
            locals: vec![
                Local {
                    ty: 0,
                    mutable: false,
                    scoped: false,
                    root: Root::Owned
                };
                2
            ],
            callees,
            entry: 0,
            blocks,
        },
        paths,
        origins: split.origins,
    })
}
