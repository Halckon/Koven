//! 单个 caller 初始化表达式中的实际来源；查询不赋予局部所有权或借用寿命。
use super::{Source, with_origin};
use crate::host::{bytes, function};
use koven_offline_kernel::{input::Span, return_origin};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitDeclaration, UnitSymbolId},
    parser::{FunctionBody, FunctionForm, Item, NameMarker, Statement, VariableKind},
    source::Span as SourceSpan,
};

struct Binding {
    initializer: ExpressionId,
    symbol: UnitSymbolId,
    locals: Vec<SourceSpan>,
}

impl Source<'_> {
    fn borrow_initializer(
        &self,
        caller: &UnitDeclaration,
        binding: &str,
    ) -> Result<Binding, String> {
        let Item::Function {
            form:
                FunctionForm::ImplicitUnitBlock(block)
                | FunctionForm::Explicit {
                    body: FunctionBody::Block(block),
                    ..
                },
            extension_receiver: None,
            ..
        } = self.item(caller.root())?
        else {
            return Err("caller needs a top-level block body".into());
        };
        let Statement::Block { elements } = self.statement(*block)? else {
            return Err("missing caller block".into());
        };
        let symbol_table = self.names.source_units()[self.unit.index()]
            .resolution()
            .symbols();
        let mut prior = Vec::new();
        let mut selected = None;
        for &statement in elements {
            let Statement::LocalVariable { declaration } = self.statement(statement)? else {
                continue;
            };
            let Item::Variable {
                kind,
                name: NameMarker::Present(name),
                initializer,
                ..
            } = self.item(*declaration)?
            else {
                continue;
            };
            if let Some(symbol) = symbol_table.iter().find(|s| {
                s.span() == *name && s.kind() == SymbolKind::Variable && s.name() == binding
            }) {
                if !matches!(kind, VariableKind::BorrowVal(_)) || selected.is_some() {
                    return Err("requires one unambiguous borrow val in the caller block".into());
                }
                selected = Some(Binding {
                    initializer: *initializer,
                    symbol: UnitSymbolId::new(self.unit, symbol.id()),
                    locals: std::mem::take(&mut prior),
                });
            } else if selected.is_none() && matches!(kind, VariableKind::Val | VariableKind::Var) {
                prior.push(*name);
            }
        }
        selected.ok_or_else(|| format!("missing borrow val {binding} in the caller block"))
    }
}

/// 返回局部声明名、本次实参名称及已证明字段声明名的半开字节区间。
pub(crate) fn initializer_origin(
    source: &str,
    leaf: &str,
    wrapper: &str,
    caller: &str,
    binding: &str,
) -> Result<(Span, Span, Span), String> {
    with_origin(source, leaf, wrapper, |facts, wrapper, input| {
        let proof = return_origin::check(&input).map_err(|e| format!("callee origin: {e:?}"))?;
        let caller = function(facts.names, caller)?;
        let binding = facts.borrow_initializer(caller, binding)?;
        if facts.typed.symbol_type(binding.symbol) != Some(wrapper.signature.return_type()) {
            return Err("borrow binding must have the exact wrapper result type".into());
        }
        let actuals = facts.direct_arguments(binding.initializer, wrapper)?;
        for (symbol, _) in actuals {
            if !binding.locals.contains(&facts.symbol_span(symbol)?) {
                return Err(
                    "wrapper arguments must be earlier ordinary locals in this caller block".into(),
                );
            }
        }
        let (symbol, operand) = actuals[proof.source_parameter()];
        Ok((
            bytes(facts.symbol_span(symbol)?),
            bytes(operand),
            proof.field_declaration().span,
        ))
    })
}
