//! 完整解构具名参数或直接调用正常返回的临时值。只有具名根可以在解构前交付。
use super::{Replay, ResolvedValue, bytes, message, type_class, with_source};
use koven_offline_kernel::destructure::{Input, ValueUse};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::SymbolKind,
    parser::{Expression, NameMarker, Statement},
    type_checking::{
        CallableResultSource, DestructuringMode, NominalKind, UnitExpressionId, UnitStatementId,
        UnitTypeId, UnitTypeKind,
    },
};

impl<'a> Replay<'a> {
    // 临时值没有可再次访问的根符号。只使用本次所选调用的返回类型，不展开函数体。
    fn split_source(&self, expr: ExpressionId) -> Result<UnitTypeId, String> {
        if let Some((_, ty)) = self.root {
            self.require_root(expr)?;
            return Ok(ty);
        }
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = self.ast.expressions().get(expr).map_err(message)?.payload()
        else {
            return Err("expected a direct factory initializer".into());
        };
        let (call, decl) = self.direct_call(expr, *callee)?;
        let signature = self
            .typed
            .signatures()
            .declaration(decl.id())
            .and_then(|d| d.callable())
            .ok_or("missing factory signature")?;
        let ty = call.return_type();
        if decl.source_unit() != self.unit
            || decl.kind() != SymbolKind::Function
            || !arguments.is_empty()
            || !type_arguments.is_empty()
            || !call.arguments().is_empty()
            || !signature.parameters().is_empty()
            || !signature.type_parameters().is_empty()
            || !signature.has_body()
            || signature.receiver().is_some()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || signature.return_type() != ty
            || self
                .typed
                .expression_type(UnitExpressionId::new(self.unit, expr))
                != Some(ty)
        {
            return Err(
                "requires a concrete zero-argument source factory with an owned result".into(),
            );
        }
        Ok(ty)
    }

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
        let Statement::LocalDestructuring {
            bindings,
            initializer,
            ..
        } = ast.statements().get(split_id).map_err(message)?.payload()
        else {
            return Err("expected complete destructuring".into());
        };
        let owner = replay.split_source(*initializer)?;
        let split = typed
            .destructuring(UnitStatementId::new(replay.unit, split_id))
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
        let project = |arg: ResolvedValue<'_>| -> Result<ValueUse, String> {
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
        };
        let mut uses = Vec::new();
        for &statement in tail {
            for arg in replay.statement_values(statement)? {
                uses.push(project(arg)?);
            }
        }
        Ok(Input {
            source_len: source.len(),
            prior_handoff,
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
