//! 单个 caller 初始化表达式中的实际来源；查询不赋予局部所有权或借用寿命。
use super::{BoundArguments, Callee, Source, with_origin};
use crate::host::{bytes, function, message};
use koven_offline_kernel::{input::Span, return_origin};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitDeclaration, UnitSymbolId},
    parser::{FunctionBody, FunctionForm, Item, NameMarker, Statement, VariableKind},
    source::Span as SourceSpan,
};

pub(super) struct Binding {
    pub(super) index: usize,
    pub(super) initializer: ExpressionId,
    pub(super) symbol: UnitSymbolId,
    locals: Vec<SourceSpan>,
}

impl Source<'_> {
    pub(super) fn block_statements(
        &self,
        caller: &UnitDeclaration,
    ) -> Result<&[StatementId], String> {
        Ok(self.function_block(caller)?.0)
    }

    pub(super) fn function_block(
        &self,
        caller: &UnitDeclaration,
    ) -> Result<(&[StatementId], Span), String> {
        if caller.source_unit() != self.unit {
            return Err("caller and consumer must be declared in the wrapper file".into());
        }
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
        let node = self.ast.statements().get(*block).map_err(message)?;
        let Statement::Block { elements } = node.payload() else {
            return Err("missing caller block".into());
        };
        Ok((elements, bytes(node.span())))
    }

    pub(super) fn borrow_initializer(
        &self,
        elements: &[StatementId],
        binding: &str,
    ) -> Result<Binding, String> {
        let symbol_table = self.names.source_units()[self.unit.index()]
            .resolution()
            .symbols();
        let mut prior = Vec::new();
        let mut selected = None;
        for (index, &statement) in elements.iter().enumerate() {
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
                    index,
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
    pub(super) fn resolved_binding_arguments(
        &self,
        wrapper: &Callee<'_>,
        binding: &Binding,
    ) -> Result<BoundArguments, String> {
        if self.typed.symbol_type(binding.symbol) != Some(wrapper.signature.return_type()) {
            return Err("borrow binding must have the exact wrapper result type".into());
        }
        self.direct_arguments(binding.initializer, wrapper)
    }

    pub(super) fn binding_arguments(
        &self,
        wrapper: &Callee<'_>,
        binding: &Binding,
    ) -> Result<BoundArguments, String> {
        let actuals = self.resolved_binding_arguments(wrapper, binding)?;
        for (symbol, _) in actuals.by_parameter {
            if !binding.locals.contains(&self.symbol_span(symbol)?) {
                return Err(
                    "wrapper arguments must be earlier ordinary locals in this caller block".into(),
                );
            }
        }
        Ok(actuals)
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
    with_origin(source, leaf, wrapper, |facts, wrapper, input, _| {
        let proof = return_origin::check(&input).map_err(|e| format!("callee origin: {e:?}"))?;
        let caller = function(facts.names, caller)?;
        let binding = facts.borrow_initializer(facts.block_statements(caller)?, binding)?;
        let actuals = facts.binding_arguments(wrapper, &binding)?;
        let (symbol, operand) = actuals.by_parameter[proof.source_parameter()];
        Ok((
            bytes(facts.symbol_span(symbol)?),
            bytes(operand),
            proof.field_declaration().span,
        ))
    })
}
