//! 只投影首条语句完整解构具名根、随后直接交付根、根的一级字段或绑定的函数。
use super::{Replay, bytes, message, type_class, with_source};
use koven_offline_kernel::destructure::{Input, ValueUse};
use lang_frontend::{
    parser::{Expression, NameMarker, Statement},
    type_checking::{DestructuringMode, NominalKind, UnitStatementId, UnitTypeKind},
};

pub(crate) fn from_source(source: &str, selected: &str) -> Result<Input, String> {
    with_source(source, |ast, names, typed| {
        let (replay, owner, statements) = Replay::open(ast, names, typed, selected)?;
        let (&first, tail) = statements.split_first().ok_or("missing destructuring")?;
        let Statement::LocalDestructuring {
            bindings,
            initializer,
            ..
        } = ast.statements().get(first).map_err(message)?.payload()
        else {
            return Err("expected initial destructuring".into());
        };
        replay.require_root(*initializer)?;
        let unit = replay.root.source_unit();
        let split = typed
            .destructuring(UnitStatementId::new(unit, first))
            .filter(|s| s.is_reachable() && s.source_type() == owner)
            .ok_or("missing reachable split for this root")?;
        let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(owner) else {
            return Err("expected a nominal source".into());
        };
        let nominal = typed
            .signatures()
            .declaration(*declaration)
            .and_then(|d| d.nominal())
            .filter(|n| n.kind() == NominalKind::ValueClass)
            .ok_or("expected a value class")?;
        let components = split.components();
        if components.len() != nominal.fields().len() || bindings.len() != components.len() {
            return Err("incomplete structural mapping".into());
        }
        // Phase 2 按字段声明给出已实例化的分量。通过绑定符号的声明区间还原模式次序。
        let mut fields = Vec::new();
        let mut order = vec![None; bindings.len()];
        for (id, (field, component)) in nominal.fields().iter().zip(components).enumerate() {
            let symbol = component.symbol();
            let binding = names.source_units()[symbol.source_unit().index()]
                .resolution()
                .symbols()
                .get(symbol.symbol().index())
                .ok_or("missing binding symbol")?;
            let position = bindings
                .iter()
                .position(|&name| name == NameMarker::Present(binding.span()))
                .ok_or("component is not bound here")?;
            order[position] = Some(id);
            fields.push((bytes(field.span()), type_class(typed, component.ty())?));
        }
        let mut uses = Vec::new();
        for &statement in tail {
            let Statement::Expression { expression } =
                ast.statements().get(statement).map_err(message)?.payload()
            else {
                return Err("expected only direct calls after the split".into());
            };
            let (arity, args) = replay.resolved_values(*expression)?;
            let (1, [arg]) = (arity, args.as_slice()) else {
                return Err("expected a unary value call".into());
            };
            let node = ast.expressions().get(arg.expression).map_err(message)?;
            let (field, span) = if matches!(node.payload(), Expression::Member { .. }) {
                let projected = replay.projected_field(arg.expression)?;
                if !nominal
                    .fields()
                    .iter()
                    .zip(components)
                    .any(|(f, c)| f.symbol() == projected.symbol && c.ty() == projected.ty)
                {
                    return Err("projection must select a field of the split source".into());
                }
                // Copy 根的所有字段都可复制，Consume 根已经移走。两者都检查根，诊断指向成员名。
                (None, projected.member)
            } else {
                let symbol = replay.name(arg.expression)?;
                let binding = if symbol == replay.root {
                    None
                } else {
                    Some(
                        components
                            .iter()
                            .position(|c| c.symbol() == symbol)
                            .ok_or("operand is not a split binding")?,
                    )
                };
                (binding, bytes(node.span()))
            };
            uses.push(ValueUse {
                field,
                span,
                parameter: arg.parameter,
            });
        }
        Ok(Input {
            source_len: source.len(),
            initializer: bytes(ast.expressions().get(*initializer).map_err(message)?.span()),
            copy: split.mode() == DestructuringMode::Copy,
            fields,
            bindings: order
                .into_iter()
                .collect::<Option<_>>()
                .ok_or("missing binding")?,
            uses,
        })
    })
}
