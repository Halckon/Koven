//! 投影两个局部的直接构造、一次同步 Borrow/Own 调用及返回名称的消费。
use crate::host::{bytes, function, message, type_class, with_source};
use koven_offline_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Statement as Step, TypeClass,
};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{DeclarationId, SymbolKind, UnitSymbolId},
    parser::{
        CallArgument, ClassifierKind, Expression, FunctionBody, FunctionForm, Item, LiteralKind,
        NameMarker, Statement, VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, ParameterMode, UnitCallTarget, UnitConstructionTarget,
        UnitTypeId,
    },
};

#[path = "../host/source.rs"]
mod source;
use source::Source;

impl<'a> Source<'a> {
    fn declared_item(&self, id: DeclarationId) -> Result<&'a Item, String> {
        let decl = self
            .names
            .index()
            .declarations()
            .get(id.index())
            .filter(|decl| decl.source_unit() == self.unit)
            .ok_or("missing selected declaration in this source")?;
        Ok(self
            .ast
            .items()
            .get(decl.root())
            .map_err(message)?
            .payload())
    }

    fn function_body(
        &self,
        decl: DeclarationId,
        arity: usize,
    ) -> Result<&'a [StatementId], String> {
        let Item::Function {
            extension_receiver: None,
            parameters,
            type_parameters,
            form,
            ..
        } = self.declared_item(decl)?
        else {
            return Err("expected an ordinary top-level function".into());
        };
        if !type_parameters.is_empty() || parameters.len() != arity {
            return Err("expected a non-generic function with the requested arity".into());
        }
        let body = match form {
            FunctionForm::Explicit {
                result_source: None,
                body: FunctionBody::Block(body),
                ..
            }
            | FunctionForm::ImplicitUnitBlock(body) => *body,
            _ => return Err("expected an owned result and block body".into()),
        };
        self.block(body)
    }

    fn arguments(&self, expr: ExpressionId) -> Result<&'a [CallArgument], String> {
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = self.expression(expr)?.payload()
        else {
            return Err("expected a direct source call".into());
        };
        if !matches!(self.expression(*callee)?.payload(), Expression::Name)
            || !type_arguments.is_empty()
        {
            return Err("expected an unqualified call without explicit type arguments".into());
        }
        if arguments
            .iter()
            .any(|arg| arg.named_prefix.is_some() || arg.mode_marker.is_some())
        {
            return Err("expected ordinary positional arguments".into());
        }
        Ok(arguments)
    }

    /// 仅投影直接 Int 字面量构造；所选类不能带有其他初始化效果。
    fn root(&self, statement: StatementId) -> Result<(UnitSymbolId, UnitTypeId), String> {
        let Statement::LocalVariable { declaration } = self.statement(statement)?.payload() else {
            return Err("expected a local declaration".into());
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = self
            .ast
            .items()
            .get(*declaration)
            .map_err(message)?
            .payload()
        else {
            return Err("expected a named immutable owning local".into());
        };
        let symbol = self.symbol_at(*name, SymbolKind::Variable)?;
        let [operand] = self.arguments(*initializer)? else {
            return Err("expected one constructor argument".into());
        };
        let ctor = self
            .typed
            .construction(self.id(*initializer))
            .ok_or("missing nominal construction")?;
        let UnitConstructionTarget::Nominal(owner) = ctor.target() else {
            return Err("expected a nominal class".into());
        };
        let Item::Classifier(class) = self.declared_item(owner)? else {
            return Err("expected a class declaration".into());
        };
        if !matches!(class.kind, ClassifierKind::Class { .. })
            || !class.type_parameters.is_empty()
            || !class.supertypes.is_empty()
            || class
                .body
                .as_ref()
                .is_some_and(|body| !body.members.is_empty())
            || !matches!(class.primary_constructor.as_ref().map(|c| c.fields.as_slice()), Some([f]) if f.kind == VariableKind::Val)
        {
            return Err(
                "expected an ordinary class with one val field and no user initialization".into(),
            );
        }
        let [arg] = ctor.arguments() else {
            return Err("expected one selected constructor field".into());
        };
        let ty = ctor.result_type();
        let int = self.builtin(BuiltinType::Int)?;
        if type_class(self.typed, ty)? != TypeClass::PureMoveOnly
            || self.typed.symbol_type(symbol) != Some(ty)
            || !matches!(
                self.expression(operand.value)?.payload(),
                Expression::Literal(LiteralKind::Integer(_))
            )
            || arg.parameter_type() != int
            || self.typed.expression_type(self.id(operand.value)) != Some(int)
        {
            return Err(
                "expected a direct literal construction of the local's exact PureMoveOnly class"
                    .into(),
            );
        }
        Ok((symbol, ty))
    }

    fn local(
        &self,
        expr: ExpressionId,
        roots: &[(UnitSymbolId, UnitTypeId); 2],
    ) -> Result<usize, String> {
        let symbol = self.named_symbol(expr)?;
        if let Some(index) = roots.iter().position(|(s, _)| *s == symbol)
            && self.typed.expression_type(self.id(expr)) == Some(roots[index].1)
        {
            return Ok(index);
        }
        Err("expected a direct name resolving to a constructed local".into())
    }

    fn call(
        &self,
        expr: ExpressionId,
        roots: &[(UnitSymbolId, UnitTypeId); 2],
        locals: &[Local],
    ) -> Result<(Vec<Parameter>, Op), String> {
        let args = self.arguments(expr)?;
        let call = self
            .typed
            .call(self.id(expr))
            .ok_or("missing selected call")?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return Err("expected a source function call".into());
        };
        if !self.function_body(target, 2)?.is_empty()
            || self.builtin(BuiltinType::Unit)? != call.return_type()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
        {
            return Err("expected an empty synchronous binary Unit function".into());
        }
        if args.len() != 2 || call.arguments().len() != args.len() {
            return Err("expected two explicit resolved arguments".into());
        }
        let mut params = Vec::new();
        let mut actuals = Vec::new();
        // 描述符已绑定所选声明和实例化形参。这里将每个位置实参连回自己的源码根。
        for (i, (arg, resolved)) in args.iter().zip(call.arguments()).enumerate() {
            if resolved.argument_index() != i || resolved.parameter_index() != i {
                return Err("expected source arguments in parameter order".into());
            }
            let delivery = match (resolved.parameter_index(), resolved.mode()) {
                (0, ParameterMode::Borrow) => Mode::Shared,
                (1, ParameterMode::Value) => Mode::Own,
                _ => return Err("expected Borrow then Own parameters".into()),
            };
            let local = self.local(arg.value, roots)?;
            if resolved.crosses_thread() || resolved.parameter_type() != roots[local].1 {
                return Err(
                    "expected a synchronous argument matching the selected parameter type".into(),
                );
            }
            params.push(Parameter {
                ty: locals[local].ty,
                mode: delivery,
            });
            actuals.push(Argument {
                local,
                span: bytes(self.expression(arg.value)?.span()),
            });
        }
        Ok((
            params,
            Op::CallUnit {
                callee: 0,
                arguments: actuals,
            },
        ))
    }
}

pub(super) fn project(source: &str, function_name: &str) -> Result<Input, String> {
    with_source(source, |ast, names, typed| {
        let decl = function(names, function_name)?;
        let facts = Source {
            ast,
            names,
            typed,
            unit: decl.source_unit(),
        };
        let &[first, second, call, ret] = facts.function_body(decl.id(), 0)? else {
            return Err("expected exactly two local declarations, a call and a return".into());
        };
        let roots = [facts.root(first)?, facts.root(second)?];
        let distinct = roots[0].1 != roots[1].1;
        let locals = [0, usize::from(distinct)]
            .map(|ty| Local {
                ty,
                mutable: false,
                scoped: false,
            })
            .to_vec();
        let call = facts.expr_statement(call)?;
        let (parameters, call_op) = facts.call(call, &roots, &locals)?;
        let Expression::Return {
            value: Some(value), ..
        } = facts.expression(facts.expr_statement(ret)?)?.payload()
        else {
            return Err("expected an explicit value return".into());
        };
        let returned = facts.local(*value, &roots)?;
        let sig = typed
            .signatures()
            .declaration(decl.id())
            .and_then(|decl| decl.callable())
            .ok_or("missing caller signature")?;
        if sig.result_source() != CallableResultSource::Owned
            || roots[returned].1 != sig.return_type()
        {
            return Err("expected the exact owned result type".into());
        }
        let statements = vec![
            Step {
                op: Op::Init(0),
                span: bytes(facts.statement(first)?.span()),
            },
            Step {
                op: Op::Init(1),
                span: bytes(facts.statement(second)?.span()),
            },
            Step {
                op: call_op,
                span: bytes(facts.expression(call)?.span()),
            },
            Step {
                op: Op::Move(returned),
                span: bytes(facts.expression(*value)?.span()),
            },
        ];
        Ok(Input {
            source_len: source.len(),
            types: vec![TypeClass::PureMoveOnly; 1 + usize::from(distinct)],
            locals,
            callees: vec![parameters],
            entry: 0,
            blocks: vec![Block {
                statements,
                edge: Edge::Return,
                span: bytes(facts.statement(ret)?.span()),
            }],
        })
    })
}
