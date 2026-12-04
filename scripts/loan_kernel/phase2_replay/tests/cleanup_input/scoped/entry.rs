//! 单文件 conventional main 依次执行直接调用，目标分支的打印轨迹可重复使用。
mod straight;

use super::{Input, Outputs, Source, Span, project_body, with_guarded_body};
use lang_frontend::{ast::StatementId, name_resolution::UnitSymbolId, parser::Expression};
use shared::zero_arg_unit_body;

#[path = "../../host/main_output.rs"]
mod shared;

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
            let main = shared::main_body(facts)?;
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
                shared::append(facts, selected, &branches, statement, &mut literals)?;
            }
            Ok(literals)
        },
    )
}
