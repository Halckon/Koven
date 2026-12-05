//! 从选中的调用者恢复已初始化的整值根；单次接收者预留和激活由独立内核判定。
mod call;
mod roots;
#[path = "../host/source.rs"]
mod source;
use source::Source as Facts;

use crate::host::{bytes, function, with_source};
use koven_offline_kernel::{
    Failure,
    input::{Argument, Span},
    receiver::{self, Effect},
};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{UnitDeclaration, UnitSymbolId},
    parser::{Expression, FunctionBody, FunctionForm, Item},
    type_checking::{CallableResultSource, UnitTypeId},
};

struct Root {
    symbol: UnitSymbolId,
    ty: UnitTypeId,
    mutable: bool,
}

impl<'a> Facts<'a> {
    fn root(&self, roots: &[Root], expr: ExpressionId) -> Result<Argument, String> {
        let symbol = self.named_symbol(expr)?;
        if let Some(local) = roots.iter().position(|root| root.symbol == symbol)
            && self.typed.expression_type(self.id(expr)) == Some(roots[local].ty)
        {
            return Ok(Argument {
                local,
                span: bytes(self.expression(expr)?.span()),
            });
        }
        Err("expected a direct name of an initialized owning root".into())
    }

    fn caller_body(
        &self,
        decl: &UnitDeclaration,
    ) -> Result<(&'a [StatementId], UnitTypeId), String> {
        let Item::Function {
            extension_receiver: None,
            parameters,
            type_parameters,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    body: FunctionBody::Block(block),
                    ..
                },
            ..
        } = self.item(decl.root())?
        else {
            return Err("requires a top-level owning-return function with a block body".into());
        };
        let signature = self
            .typed
            .signatures()
            .declaration(decl.id())
            .and_then(|signature| signature.callable())
            .ok_or("missing caller signature")?;
        if !parameters.is_empty()
            || !type_parameters.is_empty()
            || signature.receiver().is_some()
            || !signature.parameters().is_empty()
            || !signature.type_parameters().is_empty()
            || signature.result_source() != CallableResultSource::Owned
        {
            return Err("requires a concrete zero-argument caller".into());
        }
        Ok((self.block(*block)?, signature.return_type()))
    }
}

/// 将已验证调用的精确位置与根身份交付给内核或测试。
pub(super) fn with_projected_call<T>(
    source: &str,
    function_name: &str,
    inspect: impl FnOnce(&receiver::Input<'_>, usize, Option<Span>) -> Result<T, String>,
) -> Result<T, String> {
    with_source(source, |ast, names, typed| {
        let decl = function(names, function_name)?;
        let facts = Facts {
            ast,
            names,
            typed,
            unit: decl.source_unit(),
        };
        let (statements, result_type) = facts.caller_body(decl)?;
        let [prefix @ .., method, ret] = statements else {
            return Err("requires root declarations, one method call and a return".into());
        };
        let roots = prefix
            .iter()
            .map(|&id| facts.declare(id))
            .collect::<Result<Vec<_>, _>>()?;
        let return_expr = facts.expr_statement(*ret)?;
        let Expression::Return {
            value: Some(value), ..
        } = facts.expression(return_expr)?.payload()
        else {
            return Err("requires a final return of an owning root".into());
        };
        let returned = facts.root(&roots, *value)?;
        if roots[returned.local].ty != result_type {
            return Err("return root must have the exact caller result type".into());
        }
        let (receiver, operand, activation) =
            call::classify(&facts, &roots, facts.expr_statement(*method)?, source)?;
        let (operand, effect, own_parameter) = match operand {
            call::Operand::Shared(root, end) => (root, Effect::Shared(end), None),
            call::Operand::Move(root, parameter) => (root, Effect::Move, Some(parameter)),
        };
        let mutability: Vec<_> = roots.iter().map(|root| root.mutable).collect();
        let input = receiver::Input {
            source_len: source.len(),
            root_mutability: &mutability,
            receiver,
            operand,
            effect,
            activation,
        };
        inspect(&input, returned.local, own_parameter)
    })
}

#[derive(Debug)]
pub(super) struct CheckedCall {
    pub(super) result: Result<(), Failure>,
    pub(super) own_parameter: Option<Span>,
}

pub(super) fn check_call(source: &str, function_name: &str) -> Result<CheckedCall, String> {
    with_projected_call(source, function_name, |input, returned, own_parameter| {
        let result = receiver::check(input);
        // 先交付调用处的拒绝；仅成功执行的 Own 传参会使后续 return 无值可交付。
        if result.is_ok() && matches!(input.effect, Effect::Move) && input.operand.local == returned
        {
            return Err("return root was moved by the preceding call".into());
        }
        Ok(CheckedCall {
            result,
            own_parameter,
        })
    })
}
