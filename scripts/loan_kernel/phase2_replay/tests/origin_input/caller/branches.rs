//! 从单层 if 的真假两臂重放到共同出口，省略 else 时假路径直接进入后缀。
mod arm_local;
use super::{ArgumentOrder, CallerBody, Event, Outcome, Source, Span, caller, with_caller};
pub(crate) use arm_local::{ArmLocalPaths, arm_local_paths};
use koven_offline_kernel::Failure;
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
        require_else: bool,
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
        let other = match else_branch {
            Some(id) => self.arm_statements(*id)?,
            None if require_else => return Err("project caller requires an explicit else".into()),
            None => &[],
        };
        Ok(Some([self.arm_statements(*then_branch)?, other]))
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
        |facts, proof, body| {
            body.branch_paths(facts, false, |input, order, scope| {
                caller::check_at_scope_exit(proof, input, order, scope)
            })
        },
    )
}

impl CallerBody<'_> {
    /// 只有两条完整路径均通过结构验证才交付结果。每条都经过同一份前缀和合流后缀。
    /// `require_else` 为真时拒绝省略 else 的分支。
    pub(in super::super) fn branch_paths(
        mut self,
        facts: &Source<'_>,
        require_else: bool,
        check: impl Fn(&caller::Input, ArgumentOrder, Span) -> Result<Outcome, Failure>,
    ) -> Result<[Outcome; 2], String> {
        let guard = self.guard.ok_or("requires a resolved Boolean guard")?;
        let mut branch = None;
        for (index, &statement) in self.remaining.iter().enumerate() {
            if let Some(arms) = facts.guarded_arms(statement, guard, require_else)?
                && branch.replace((index, arms)).is_some()
            {
                return Err("requires exactly one if on the caller guard".into());
            }
        }
        let (index, arms) = branch.ok_or("missing caller branch")?;
        let before = &self.remaining[..index];
        let after = &self.remaining[index + 1..];
        let [left, right] = arms.map(|arm| {
            self.input.events.clear();
            self.input.parameters.clear();
            for &statement in before.iter().chain(arm).chain(after) {
                self.push(facts, statement)?;
            }
            self.input.events.push(Event::End { at: self.scope.end });
            check(&self.input, self.order, self.scope).map_err(|e| format!("branch path: {e:?}"))
        });
        Ok([left?, right?])
    }
}
