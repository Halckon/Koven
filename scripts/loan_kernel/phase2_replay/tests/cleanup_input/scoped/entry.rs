//! 单文件 conventional main 依次执行直接调用，目标分支的打印轨迹可重复使用。
mod straight;

use super::{Input, Outputs, Source, Span, project_body, with_guarded_body};
use lang_frontend::{
    ast::StatementId,
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{Expression, FunctionBody, FunctionForm, Item, LiteralKind},
    type_checking::{
        BuiltinType, CallableResultSource, IntrinsicTypeConstructor, ParameterMode, UnitCallTarget,
        UnitTypeKind,
    },
};

pub(in super::super::super) fn scoped_main_output_literals(
    source: &str,
    path: &std::path::Path,
    target: &str,
) -> Result<Vec<Span>, String> {
    main_output(source, path, target, project_body, false)
}

pub(in super::super) fn main_output(
    source: &str,
    path: &std::path::Path,
    target: &str,
    project: impl FnOnce(
        &Source<'_>,
        UnitSymbolId,
        StatementId,
        usize,
    ) -> Result<(Input, Outputs), String>,
    allow_straight_calls: bool,
) -> Result<Vec<Span>, String> {
    with_guarded_body(
        source,
        Some(path),
        target,
        |facts, selected, guard, body| {
            let main = main_body(facts)?;
            let (input, outputs) = project(facts, guard, body, source.len())?;
            let branches = outputs.by_branch(&input)?;
            let mut literals = Vec::new();
            for &statement in facts.block(main)? {
                let expr = facts.expr_statement(statement)?;
                if allow_straight_calls
                    && matches!(facts.expression(expr)?.payload(), Expression::Call { arguments, .. } if arguments.is_empty())
                {
                    literals.extend(straight::output(facts, expr, source.len())?);
                    continue;
                }
                let (call, operand) = facts.unary_call(expr)?;
                match call.target() {
                    UnitCallTarget::Declaration(id) if id == selected => {
                        let Expression::Literal(LiteralKind::Boolean(value)) =
                            facts.expression(operand)?.payload()
                        else {
                            return Err("expected a Boolean literal for the guarded target".into());
                        };
                        literals.extend(branches.get(value).ok_or("missing target branch")?);
                    }
                    _ if facts.is_string_print(call)? => {
                        literals.push(facts.literal_text(operand)?);
                    }
                    _ => return Err("unexpected call target in main".into()),
                }
            }
            Ok(literals)
        },
    )
}

fn main_body(facts: &Source<'_>) -> Result<StatementId, String> {
    // 单文件入口包含本文件的 private 声明，成员函数不会进入顶层声明索引。
    let mut named = facts
        .names
        .index()
        .declarations()
        .iter()
        .filter(|decl| {
            decl.source_unit() == facts.unit
                && decl.kind() == SymbolKind::Function
                && decl.name() == "main"
        })
        .peekable();
    if named.peek().is_none() {
        return Err("missing function main".into());
    }
    let string = facts.builtin(BuiltinType::String)?;
    let unit = facts.builtin(BuiltinType::Unit)?;
    let mut candidate = None;
    for decl in named {
        let signature = facts
            .typed
            .signatures()
            .declaration(decl.id())
            .and_then(|decl| decl.callable())
            .ok_or("missing main signature")?;
        // 先按入口参数形状排除普通重载；保留可能返回 Result 的竞争入口。
        let process_parameters = match signature.parameters() {
            [] => true,
            [param] if param.mode() == ParameterMode::Borrow => matches!(
                facts.typed.types().get(param.ty()),
                Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::Array, arguments })
                    if arguments.as_slice() == [string]
            ),
            _ => false,
        };
        if signature.receiver().is_some()
            || !signature.type_parameters().is_empty()
            || !process_parameters
        {
            continue;
        }
        if signature.return_type() != unit {
            // 标准 Result 由前端授予声明身份；该类入口的 Display 和退出行为超出本切片。
            if matches!(facts.typed.types().get(signature.return_type()),
                Some(UnitTypeKind::Nominal { declaration, arguments })
                    if Some(*declaration) == facts.names.builtin_result_declaration()
                        && matches!(arguments.as_slice(), [ok, _] if *ok == unit))
            {
                return Err("possible Result entry outside the Unit main profile".into());
            }
            continue;
        }
        if candidate.replace((decl, signature)).is_some() {
            return Err("ambiguous function main: multiple possible process entries".into());
        }
    }
    let (main, signature) =
        candidate.ok_or("expected a top-level non-generic zero-argument Unit main block")?;
    zero_arg_unit_body(facts, main, signature)
        .map_err(|_| "expected a top-level non-generic zero-argument Unit main block".to_owned())
}

fn zero_arg_unit_body(
    facts: &Source<'_>,
    decl: &lang_frontend::name_resolution::UnitDeclaration,
    signature: &lang_frontend::type_checking::UnitCallableSignature,
) -> Result<StatementId, String> {
    match facts.item(decl.root())? {
        Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::ImplicitUnitBlock(block)
                | FunctionForm::Explicit {
                    result_source: None,
                    body: FunctionBody::Block(block),
                    ..
                },
            ..
        } if type_parameters.is_empty()
            && parameters.is_empty()
            && signature.parameters().is_empty()
            && signature.receiver().is_none()
            && signature.type_parameters().is_empty()
            && signature.return_type() == facts.builtin(BuiltinType::Unit)?
            && signature.result_source() == CallableResultSource::Owned =>
        {
            Ok(*block)
        }
        _ => Err("expected a top-level non-generic zero-argument Unit block".into()),
    }
}
