//! carrier 生产者证明（镜像前端 `range_producer`）：被调方是范围构造（`rangeView`），或其函数体
//! 只有表达式体或唯一的末尾 `return`，并把自己声明的来源原样交给已证明的生产者。递归环不能从
//! 签名自举出证明；被调方不在当前文件时无从核对，一律不承认。
use super::{Builder, borrow_return::ReturnSource};
use crate::{
    ast::ExpressionId,
    name_resolution::{DeclarationId, SymbolKind},
    parser::{
        BorrowReturnSource, Expression, FunctionBody, FunctionForm, FunctionResultSource, Item,
        NameMarker, Statement,
    },
    type_checking::UnitCallTarget,
};

impl Builder<'_> {
    /// 调用 `call` 的被调方是否为已证明的 carrier 生产者。`visiting` 是正在证明的声明（成环即否）。
    pub(super) fn proven_producer(
        &self,
        call: ExpressionId,
        visiting: &mut Vec<DeclarationId>,
    ) -> Result<bool, String> {
        let Some(facts) = self.src.typed.call(self.src.id(call)) else {
            return Ok(false);
        };
        if facts.range_construction().is_some() {
            return Ok(true);
        }
        let UnitCallTarget::Declaration(id) = facts.target() else {
            return Ok(false);
        };
        let Some(decl) = self
            .src
            .names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == id)
        else {
            return Ok(false);
        };
        if visiting.contains(&id) || decl.source_unit() != self.src.unit {
            return Ok(false);
        }
        let Item::Function {
            parameters,
            extension_receiver,
            form:
                FunctionForm::Explicit {
                    result_source: Some(FunctionResultSource::Carrier(syntax)),
                    body,
                    ..
                },
            ..
        } = self.src.item(decl.root())?
        else {
            return Ok(false);
        };
        let source = match syntax.source {
            BorrowReturnSource::Parameter(NameMarker::Present(name)) => {
                let text = |span| {
                    let at = super::source::bytes(span);
                    &self.text[at.start..at.end]
                };
                let Some(at) = parameters.iter().find_map(|p| match p.name {
                    NameMarker::Present(at) if text(at) == text(name) => Some(at),
                    _ => None,
                }) else {
                    return Ok(false);
                };
                ReturnSource::Parameter(
                    self.src.symbol_at(at, SymbolKind::ValueParameter)?,
                    super::source::bytes(at),
                )
            }
            BorrowReturnSource::Receiver(_) if extension_receiver.is_some() => {
                ReturnSource::Receiver
            }
            _ => return Ok(false),
        };
        let Some(returned) = self.terminal_return(*body)? else {
            return Ok(false);
        };
        let returned = self.ungroup(returned)?;
        if !matches!(
            self.src.expression(returned)?.payload(),
            Expression::Call { .. }
        ) {
            return Ok(false);
        }
        visiting.push(id);
        let proven =
            self.produces_from(returned, source)? && self.proven_producer(returned, visiting)?;
        visiting.pop();
        Ok(proven)
    }

    /// 前端 `returned_expression`：表达式体，或块的末尾语句是带值的 `return` 且块内只有这一个
    /// `return`。
    fn terminal_return(&self, body: FunctionBody) -> Result<Option<ExpressionId>, String> {
        let block = match body {
            FunctionBody::Expression { expression, .. } => return Ok(Some(expression)),
            FunctionBody::Absent => return Ok(None),
            FunctionBody::Block(block) => block,
        };
        let node = self.src.statement(block)?;
        let Statement::Block { elements } = node.payload() else {
            return Ok(None);
        };
        let Some(last) = elements.last() else {
            return Ok(None);
        };
        let Statement::Expression { expression } = self.src.statement(*last)?.payload() else {
            return Ok(None);
        };
        let Expression::Return {
            value: Some(value), ..
        } = self.src.expression(*expression)?.payload()
        else {
            return Ok(None);
        };
        let span = node.span();
        let returns = self
            .src
            .ast
            .expressions()
            .iter()
            .filter(|(_, n)| {
                span.start() <= n.span().start()
                    && n.span().end() <= span.end()
                    && matches!(n.payload(), Expression::Return { .. })
            })
            .count();
        Ok((returns == 1).then_some(*value))
    }
}
