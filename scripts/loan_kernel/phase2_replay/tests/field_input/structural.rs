//! 完整解构具名参数、工厂返回值或直接构造的临时值。只有具名根可以在解构前交付。
mod initializer;
pub(crate) mod join;
use super::{Replay, ResolvedValue, bytes, message, type_class, with_source};
use koven_offline_kernel::destructure::{Input, ValueUse};
use koven_offline_kernel::input::Span;
use lang_frontend::{
    ast::StatementId,
    parser::{Expression, NameMarker, Statement},
    type_checking::{
        DestructuringMode, NominalKind, UnitDestructuringComponent, UnitNominalSignature,
        UnitStatementId, UnitTypeKind,
    },
};

impl<'a> Replay<'a> {
    fn statement_values(&self, statement: StatementId) -> Result<Vec<ResolvedValue<'a>>, String> {
        let Statement::Expression { expression } = self
            .ast
            .statements()
            .get(statement)
            .map_err(message)?
            .payload()
        else {
            return Err("expected a direct call".into());
        };
        let (arity, args) = self.resolved_values(*expression)?;
        if arity != args.len() {
            return Err("expected all value arguments".into());
        }
        Ok(args)
    }
}

pub(crate) fn from_source(source: &str, selected: &str) -> Result<Input, String> {
    Ok(with_origins(source, selected)?.0)
}

/// 直接构造时额外按字段声明顺序保留右侧实参区间，供交付和退出义务回查。
pub(crate) fn with_origins(source: &str, selected: &str) -> Result<(Input, Vec<Span>), String> {
    with_source(source, |ast, names, typed| {
        let (replay, statements) = Replay::open(ast, names, typed, selected)?;
        let (&first, tail) = statements.split_first().ok_or("missing destructuring")?;
        let (prior_handoff, split_id, tail) = if matches!(
            ast.statements().get(first).map_err(message)?.payload(),
            Statement::Expression { .. }
        ) {
            let args = replay.statement_values(first)?;
            let [arg] = args.as_slice() else {
                return Err("expected a single prior whole-root argument".into());
            };
            let value = arg.expression;
            replay.require_root(value)?;
            let span = bytes(ast.expressions().get(value).map_err(message)?.span());
            let (&split_id, rest) = tail.split_first().ok_or("missing destructuring")?;
            (Some(span), split_id, rest)
        } else {
            (None, first, tail)
        };
        let mut split = replay.split(split_id, source.len())?;
        split.input.prior_handoff = prior_handoff;
        for &statement in tail {
            for arg in replay.statement_values(statement)? {
                let usage = split.project(&replay, &arg)?;
                split.input.uses.push(usage);
            }
        }
        Ok((split.input, split.origins))
    })
}

struct Split<'a> {
    input: Input,
    origins: Vec<Span>,
    components: &'a [UnitDestructuringComponent],
    nominal: &'a UnitNominalSignature,
}

impl<'a> Replay<'a> {
    fn split(&self, split_id: StatementId, source_len: usize) -> Result<Split<'a>, String> {
        let (ast, names, typed) = (self.ast, self.names, self.typed);
        let Statement::LocalDestructuring {
            bindings,
            initializer,
            ..
        } = ast.statements().get(split_id).map_err(message)?.payload()
        else {
            return Err("expected complete destructuring".into());
        };
        let split = typed
            .destructuring(UnitStatementId::new(self.unit, split_id))
            .filter(|s| s.is_reachable())
            .ok_or("missing reachable split for this root")?;
        let Some(UnitTypeKind::Nominal { declaration, .. }) =
            typed.types().get(split.source_type())
        else {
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
        let origins = self.initializer_origins(*initializer, split, nominal)?;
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
        let input = Input {
            source_len,
            prior_handoff: None,
            initializer: bytes(ast.expressions().get(*initializer).map_err(message)?.span()),
            copy: split.mode() == DestructuringMode::Copy,
            fields,
            bindings: order
                .into_iter()
                .collect::<Option<_>>()
                .ok_or("missing binding")?,
            uses: vec![],
        };
        Ok(Split {
            input,
            origins,
            components,
            nominal,
        })
    }
}

impl Split<'_> {
    fn project(&self, replay: &Replay<'_>, arg: &ResolvedValue<'_>) -> Result<ValueUse, String> {
        let (ast, nominal, components) = (replay.ast, self.nominal, self.components);
        let expression = arg.expression;
        let node = ast.expressions().get(expression).map_err(message)?;
        let (field, span) = if matches!(node.payload(), Expression::Member { .. }) {
            let projected = replay.projected_field(expression)?;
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
            let symbol = replay.name(expression)?;
            let binding = if Some(symbol) == replay.root.map(|(root, _)| root) {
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
        Ok(ValueUse {
            field,
            span,
            parameter: arg.parameter,
        })
    }
}
