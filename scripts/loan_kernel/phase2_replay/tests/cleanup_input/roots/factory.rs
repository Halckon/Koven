//! 从实际调用目标读取工厂的输出和正常返回的资源构造。
use super::{Source, Span};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SymbolKind,
    parser::{Expression, FunctionBody, FunctionForm, Item},
    type_checking::{CallableResultSource, UnitCallTarget, UnitTypeId, UnitTypeRefId},
};

impl Source<'_> {
    /// 零参调用的实际目标必须先完成字面量打印，再直接构造并返回新的词法资源。
    pub(super) fn factory(
        &self,
        expr: ExpressionId,
    ) -> Result<(UnitTypeId, Span, Vec<Span>), String> {
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = self.expression(expr)?.payload()
        else {
            return Err("expected a direct factory call".into());
        };
        if !arguments.is_empty()
            || !type_arguments.is_empty()
            || !matches!(self.expression(*callee)?.payload(), Expression::Name)
        {
            return Err("requires a direct zero-argument factory call".into());
        }
        let call = self
            .typed
            .call(self.id(expr))
            .ok_or("missing resolved factory call")?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return Err("expected a source factory".into());
        };
        let decl = self
            .names
            .index()
            .declarations()
            .get(target.index())
            .filter(|d| d.source_unit() == self.unit && d.kind() == SymbolKind::Function)
            .ok_or("expected a top-level factory in the selected source")?;
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    type_ref,
                    result_source: None,
                    body: FunctionBody::Block(block),
                    ..
                },
            ..
        } = self.item(decl.root())?
        else {
            return Err("expected a factory with an owned result and a block body".into());
        };
        let ty = call.return_type();
        if !parameters.is_empty()
            || !type_parameters.is_empty()
            || call.receiver().is_some()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || self
                .typed
                .type_ref_type(UnitTypeRefId::new(self.unit, *type_ref))
                != Some(ty)
            || self.typed.expression_type(self.id(expr)) != Some(ty)
        {
            return Err("factory must return an owned value of its exact declared type".into());
        }
        let [prefix @ .., last] = self.block(*block)? else {
            return Err("factory needs a final return".into());
        };
        let mut prints = Vec::new();
        for &statement in prefix {
            prints.push(self.literal_text(self.print_operand(self.expr_statement(statement)?)?)?);
        }
        let Expression::Return {
            value: Some(value), ..
        } = self.expression(self.expr_statement(*last)?)?.payload()
        else {
            return Err("factory must end with a returned construction".into());
        };
        let (constructed, literal) = self.constructor(*value)?;
        if constructed != ty {
            return Err("returned constructor differs from the factory result type".into());
        }
        Ok((ty, literal, prints))
    }
}
