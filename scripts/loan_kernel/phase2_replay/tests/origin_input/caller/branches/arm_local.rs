//! 单臂创建借用的单层分支；共同后缀在两条互斥路径上分别执行。
use super::super::{Owner, Source, check_last_use, function, with_origin};
use koven_offline_kernel::{
    field_values,
    return_origin::{
        self,
        caller::{Event, Outcome},
    },
};
use lang_frontend::{ast::StatementId, parser::Statement};

#[derive(Debug)]
pub(crate) struct ArmLocalPaths {
    pub borrowed_in_then: bool,
    pub borrowed: Outcome,
    /// 普通整值结果，依照前缀 owner 声明顺序。
    pub unborrowed: Vec<field_values::Outcome>,
}

fn moves_without_binding<'a>(
    facts: &Source<'_>,
    statements: impl Iterator<Item = &'a StatementId>,
    owners: &[Owner],
    origin: return_origin::Input,
) -> Result<Vec<field_values::Outcome>, String> {
    let mut uses = vec![Vec::new(); owners.len()];
    let mut parameters = Vec::new();
    for &statement in statements {
        let Event::Consume {
            argument,
            parameter,
            ..
        } = facts.caller_event(statement, None, owners, &mut parameters)?
        else {
            return Err("unbound path requires whole-owner consumption".into());
        };
        uses[argument.local].push(field_values::ValueUse {
            field: None,
            parameter,
            span: argument.span,
        });
    }
    let parameters = parameters
        .into_iter()
        .map(|p| field_values::ValueParameter {
            ty: p.ty,
            mode: p.mode,
            span: p.span,
        })
        .collect();
    let mut input = field_values::Input {
        source_len: origin.source_len,
        types: origin.types,
        owner: 0,
        fields: vec![],
        parameters,
        uses: vec![],
    };
    owners
        .iter()
        .zip(uses)
        .map(|(owner, uses)| {
            input.owner = owner.ty;
            input.uses = uses;
            field_values::check(&input).map_err(|e| format!("unbound owner: {e:?}"))
        })
        .collect()
}

pub(crate) fn arm_local_paths(
    source: &str,
    leaf: &str,
    wrapper: &str,
    caller: &str,
    binding: &str,
) -> Result<ArmLocalPaths, String> {
    with_origin(
        source,
        leaf,
        wrapper,
        |facts, wrapper, mut origin, mut types| {
            let declaration = function(facts.names, caller)?;
            let guard = facts
                .caller_guard(declaration)?
                .ok_or("requires a Boolean guard")?;
            let (body, _) = facts.function_block(declaration)?;
            let mut split = 0;
            while let Some(&s) = body.get(split)
                && matches!(facts.statement(s)?, Statement::LocalVariable { .. })
            {
                split += 1;
            }
            let (prefix, rest) = body.split_at(split);
            let (&branch, join) = rest.split_first().ok_or("missing caller branch")?;
            let [then_arm, else_arm] = facts
                .guarded_arms(branch, guard, false)?
                .ok_or("expected a direct if/else after owner initialization")?;
            let owners = facts.caller_owners(prefix, &mut origin.types, &mut types)?;
            let proof =
                return_origin::check(&origin).map_err(|e| format!("callee origin: {e:?}"))?;
            let starts_with_local = |arm: &[StatementId]| -> Result<bool, String> {
                Ok(matches!(
                    arm.first().map(|&s| facts.statement(s)).transpose()?,
                    Some(Statement::LocalVariable { .. })
                ))
            };
            let (borrowed_in_then, borrowed, unborrowed) =
                match (starts_with_local(then_arm)?, starts_with_local(else_arm)?) {
                    (true, false) => (true, then_arm, else_arm),
                    (false, true) => (false, else_arm, then_arm),
                    _ => return Err("exactly one branch must begin with a borrow val".into()),
                };
            let binding = facts.borrow_initializer(borrowed, binding)?;
            if binding.index != 0 {
                return Err("the first arm statement must initialize the borrow".into());
            }
            let actuals = facts.resolved_binding_arguments(wrapper, &binding)?;
            let (mut input, order) = facts.caller_input(actuals, &binding, borrowed[0], &owners)?;
            for &s in borrowed[1..].iter().chain(join) {
                let event =
                    facts.caller_event(s, Some(binding.symbol), &owners, &mut input.parameters)?;
                input.events.push(event);
            }
            let borrowed = check_last_use(&proof, input, order)?;
            let unborrowed =
                moves_without_binding(facts, unborrowed.iter().chain(join), &owners, origin)?;
            Ok(ArmLocalPaths {
                borrowed_in_then,
                borrowed,
                unborrowed,
            })
        },
    )
}
