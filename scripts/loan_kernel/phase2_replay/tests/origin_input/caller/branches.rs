//! 在已经建立结果绑定的单层 if/else 上，沿两条正常路径重放到共同作用域出口。
mod arm_local;
use super::{Event, Outcome, Source, caller, with_caller};
pub(crate) use arm_local::{ArmLocalPaths, arm_local_paths};
use lang_frontend::{
    ast::StatementId,
    name_resolution::UnitSymbolId,
    parser::{Expression, Statement},
};

impl Source<'_> {
    fn arm_statements(&self, id: StatementId) -> Result<&[StatementId], String> {
        let Statement::ControlBody { elements } = self.statement(id)? else {
            return Err("requires a direct branch body".into());
        };
        Ok(elements)
    }

    fn guarded_arms(
        &self,
        id: StatementId,
        guard: UnitSymbolId,
    ) -> Result<Option<[&[StatementId]; 2]>, String> {
        let Expression::If {
            condition,
            then_branch,
            else_branch,
            ..
        } = self.statement_expression(id)?
        else {
            return Ok(None);
        };
        if self.symbol(*condition)? != guard {
            return Err("if must use the caller guard".into());
        }
        let other = else_branch.ok_or("requires an explicit else arm")?;
        Ok(Some([
            self.arm_statements(*then_branch)?,
            self.arm_statements(other)?,
        ]))
    }
}

pub(crate) fn branch_outcomes(
    source: &str,
    leaf: &str,
    wrapper: &str,
    caller: &str,
    binding: &str,
) -> Result<[Outcome; 2], String> {
    with_caller(
        source,
        leaf,
        wrapper,
        caller,
        binding,
        |facts, proof, mut body| {
            let guard = body.guard.ok_or("requires a resolved Boolean guard")?;
            let mut branch = None;
            for (index, &statement) in body.remaining.iter().enumerate() {
                if let Some(arms) = facts.guarded_arms(statement, guard)?
                    && branch.replace((index, arms)).is_some()
                {
                    return Err("requires exactly one if on the caller guard".into());
                }
            }
            let (index, arms) = branch.ok_or("missing caller branch")?;
            let before = &body.remaining[..index];
            let after = &body.remaining[index + 1..];
            // 只有两条完整路径均通过结构验证才交付结果。每条都经过同一份前缀和合流后缀。
            let [left, right] = arms.map(|arm| {
                body.input.events.clear();
                body.input.parameters.clear();
                for &statement in before.iter().chain(arm).chain(after) {
                    body.push(facts, statement)?;
                }
                body.input.events.push(Event::End { at: body.scope.end });
                caller::check_at_scope_exit(proof, &body.input, body.order, body.scope)
                    .map_err(|e| format!("branch path: {e:?}"))
            });
            Ok([left?, right?])
        },
    )
}
