//! 从已完成的完整解构进入一个菱形。逐路径输入和整图从同一快照独立构造。
use super::super::intern;
use super::{Input, Replay, Span, bytes, message, with_source};
use koven_offline_kernel::input::{
    self, Argument, Block, Edge, Local, Mode, Op, Parameter, Statement as Step, TypeClass,
};
use lang_frontend::{
    ast::StatementId,
    parser::{Expression, Statement},
    type_checking::{BuiltinType, ParameterMode},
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

pub(crate) fn from_source(source: &str, selected: &str) -> Result<Projection, String> {
    with_source(source, |ast, names, typed| {
        let (replay, signature, body) = Replay::open_body(ast, names, typed, selected)?;
        let [guard] = signature.parameters() else {
            return Err("expected one Boolean guard".into());
        };
        let [first, branch, tail @ ..] = body else {
            return Err("expected a split followed by one branch".into());
        };
        let split = replay.split(*first, source.len())?;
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
        let yes = arm(&replay, then_branch)?;
        let no = match else_branch {
            Some(id) => arm(&replay, id)?,
            None => (&[][..], at_join),
        };
        // 只剥离公共出口的末尾无值返回。臂内提前返回和带值返回继续走拒绝路径。
        let (tail, exit) = if let Some((&last, prefix)) = tail.split_last() {
            let statement = ast.statements().get(last).map_err(message)?;
            if let Statement::Expression { expression } = statement.payload()
                && let Expression::Return {
                    keyword_span,
                    value: None,
                } = ast
                    .expressions()
                    .get(*expression)
                    .map_err(message)?
                    .payload()
            {
                (prefix, bytes(*keyword_span))
            } else {
                let end = bytes(statement.span()).end;
                (tail, Span { start: end, end })
            }
        } else {
            (tail, at_join)
        };
        let condition = bytes(ast.expressions().get(*condition).map_err(message)?.span());
        project(&replay, split, condition, [yes, no, (tail, exit)])
    })
}

fn project(
    replay: &Replay<'_>,
    split: super::Split<'_>,
    condition: Span,
    parts: [(&[StatementId], Span); 3],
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
    for (index, (statements, span)) in parts.into_iter().enumerate() {
        let mut block = Block {
            statements: vec![],
            edge: if index == 2 {
                Edge::Return
            } else {
                Edge::Goto(3)
            },
            span,
        };
        match statements {
            [] => {}
            [id] => {
                let args = replay.statement_values(*id)?;
                let [arg] = args.as_slice() else {
                    return Err("expected a unary binding handoff".into());
                };
                let callee = intern(
                    &mut callees,
                    (arg.symbol, arg.instance),
                    vec![Parameter {
                        ty: 0,
                        mode: Mode::Own,
                    }],
                );
                let usage = split.project(replay, arg)?;
                let local = bindings
                    .iter()
                    .position(|&field| Some(field) == usage.field)
                    .ok_or("expected a split binding")?;
                for (path, input) in paths.iter_mut().enumerate() {
                    if index == path || index == 2 {
                        input.uses.push(usage);
                    }
                }
                block.statements.push(Step {
                    op: Op::CallUnit {
                        callee,
                        arguments: vec![Argument {
                            local,
                            span: usage.span,
                        }],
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
                    scoped: false
                };
                2
            ],
            callees: callees.into_iter().map(|(_, params)| params).collect(),
            entry: 0,
            blocks,
        },
        paths,
        origins: split.origins,
    })
}
