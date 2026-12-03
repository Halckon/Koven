//! 投影两个局部的直接构造、同步 Borrow/Own 调用、可选的字段调用后赋值及返回名称的消费。
use crate::host::{bytes, function, message, type_class, with_source};
use koven_offline_kernel::input::{
    Argument, Block, Edge, Field, Input, Local, Mode, Op, Parameter, Span, Statement as Step,
    TypeClass,
};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{DeclarationId, SymbolKind, UnitSymbolId},
    parser::{
        AssignmentOperator, CallArgument, ClassifierKind, Expression, FunctionBody, FunctionForm,
        Item, LiteralKind, NameMarker, Statement, VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode,
        UnitAggregateProjectionReceiver, UnitCallTarget, UnitConstructionTarget, UnitTypeId,
    },
};

#[path = "../host/deinit.rs"]
mod deinit;
#[path = "../host/print.rs"]
mod print;
#[path = "../host/source.rs"]
mod source;
use source::Source;

struct Root {
    mutable: bool,
    symbol: UnitSymbolId,
    ty: UnitTypeId,
    field: UnitSymbolId,
    print: Option<Span>,
}

struct SourceCall {
    op: Op,
    parameters: Vec<Parameter>,
    parameter_spans: [Span; 2],
}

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

    fn root(&self, statement: StatementId) -> Result<Root, String> {
        let Statement::LocalVariable { declaration } = self.statement(statement)?.payload() else {
            return Err("expected a local declaration".into());
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = self.item(*declaration)?
        else {
            return Err("expected a named owning local".into());
        };
        let symbol = self.symbol_at(*name, SymbolKind::Variable)?;
        let mutable = match kind {
            VariableKind::Val => false,
            VariableKind::Var => true,
            VariableKind::BorrowVal(_) => return Err("expected an owning local".into()),
        };
        let (ty, field, print) = self.int_root_constructor(*initializer)?;
        if self.typed.symbol_type(symbol) != Some(ty) {
            return Err("constructor differs from the local type".into());
        }
        Ok(Root {
            mutable,
            symbol,
            ty,
            field,
            print,
        })
    }

    /// 初始值和替换值共用同一份 nominal 构造及 Int 字面量检查。
    fn int_root_constructor(
        &self,
        expr: ExpressionId,
    ) -> Result<(UnitTypeId, UnitSymbolId, Option<Span>), String> {
        let [operand] = self.arguments(expr)? else {
            return Err("expected one constructor argument".into());
        };
        let ctor = self
            .typed
            .construction(self.id(expr))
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
        let members = class
            .body
            .as_ref()
            .map_or(&[][..], |body| body.members.as_slice());
        let print = match (type_class(self.typed, ty)?, members) {
            (TypeClass::PureMoveOnly, []) => None,
            (TypeClass::LexicalResource, [member]) => {
                let descriptor = self
                    .typed
                    .signatures()
                    .declaration(owner)
                    .and_then(|d| d.nominal())
                    .and_then(|n| n.deinit());
                match deinit::body(self, *member, descriptor)? {
                    [] => None,
                    [statement] => {
                        let value = self.print_operand(self.expr_statement(*statement)?)?;
                        Some(self.literal_text(value)?)
                    }
                    _ => return Err("expected at most one deinit print".into()),
                }
            }
            _ => return Err("expected no class members or only deinit".into()),
        };
        if self.typed.expression_type(self.id(expr)) != Some(ty)
            || arg.argument() != self.id(operand.value)
            || arg.parameter_index() != 0
            || arg.evaluation_index() != 0
            || !matches!(
                self.expression(operand.value)?.payload(),
                Expression::Literal(LiteralKind::Integer(_))
            )
            || arg.parameter_type() != int
            || self.typed.expression_type(self.id(operand.value)) != Some(int)
        {
            return Err("expected a direct literal construction of the local's exact class".into());
        }
        Ok((
            ty,
            arg.parameter_symbol()
                .ok_or("missing source constructor field")?,
            print,
        ))
    }

    fn replacement(&self, statement: StatementId, roots: &[Root; 2]) -> Result<Step, String> {
        let expr = self.expr_statement(statement)?;
        let Expression::Assignment {
            target,
            value,
            operator: AssignmentOperator::Assign,
            ..
        } = self.expression(expr)?.payload()
        else {
            return Err("expected a direct root assignment after the field call".into());
        };
        let slot = self.local(*target, roots)?;
        let assignment = self
            .typed
            .assignment(self.id(expr))
            .ok_or("missing typed assignment")?;
        let root = &roots[slot];
        if !root.mutable
            || assignment.target() != self.id(*target)
            || assignment.value() != self.id(*value)
            || assignment.operator() != AssignmentOperator::Assign
            || !assignment.falls_through()
            || assignment.target_type() != root.ty
        {
            return Err("expected an assignment to the resolved mutable root".into());
        }
        let rhs = self.expression(*value)?;
        let op = if matches!(rhs.payload(), Expression::Name) {
            let from = self.local(*value, roots)?;
            if roots[from].ty != root.ty
                || self.typed.expression_category(self.id(*value))
                    != Some(ExpressionCategory::Place)
            {
                return Err("expected a root place of the target's nominal type".into());
            }
            Op::ReplaceFrom {
                source: Argument {
                    local: from,
                    span: bytes(rhs.span()),
                },
                to: slot,
            }
        } else {
            if self.int_root_constructor(*value)? != (root.ty, root.field, root.print) {
                return Err("expected a fresh value of the mutable root's nominal type".into());
            }
            Op::ReplaceFresh(slot)
        };
        Ok(Step {
            op,
            span: bytes(self.statement(statement)?.span()),
        })
    }

    fn local(&self, expr: ExpressionId, roots: &[Root; 2]) -> Result<usize, String> {
        let symbol = self.named_symbol(expr)?;
        if let Some(index) = roots.iter().position(|root| root.symbol == symbol)
            && self.typed.expression_type(self.id(expr)) == Some(roots[index].ty)
        {
            return Ok(index);
        }
        Err("expected a direct name resolving to a constructed local".into())
    }

    /// 字段类型用于绑定 Shared 形参；同一投影的 receiver 决定被借用的根槽。
    fn borrowed_place(
        &self,
        expr: ExpressionId,
        roots: &[Root; 2],
        expected: UnitTypeId,
    ) -> Result<(usize, Option<Span>), String> {
        let Expression::Member {
            receiver,
            safe: false,
            ..
        } = self.expression(expr)?.payload()
        else {
            let local = self.local(expr, roots)?;
            if roots[local].ty != expected {
                return Err("borrowed root differs from selected parameter type".into());
            }
            return Ok((local, None));
        };
        let local = self.local(*receiver, roots)?;
        let field = self
            .typed
            .aggregate_projection(self.id(expr))
            .filter(|p| {
                p.receiver() == UnitAggregateProjectionReceiver::Expression(self.id(*receiver))
                    && p.field() == roots[local].field
                    && p.ty() == expected
            })
            .ok_or("expected the selected field of the constructed owner")?
            .field();
        let decl = self.names.source_units()[field.source_unit().index()]
            .resolution()
            .symbols()
            .get(field.symbol().index())
            .ok_or("missing field declaration")?;
        Ok((local, Some(bytes(decl.span()))))
    }

    fn call(
        &self,
        expr: ExpressionId,
        roots: &[Root; 2],
        locals: &[Local],
        types: &mut Vec<TypeClass>,
    ) -> Result<SourceCall, String> {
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
        let ([first, second], [shared, own]) = (args, call.arguments()) else {
            return Err("expected two explicit resolved arguments".into());
        };
        for (i, (binding, mode)) in [(shared, ParameterMode::Borrow), (own, ParameterMode::Value)]
            .into_iter()
            .enumerate()
        {
            if binding.argument_index() != i
                || binding.parameter_index() != i
                || binding.mode() != mode
                || binding.crosses_thread()
            {
                return Err("expected synchronous positional Borrow then Own arguments".into());
            }
        }
        let signature = self
            .typed
            .signatures()
            .declaration(target)
            .and_then(|d| d.callable())
            .ok_or("missing selected source signature")?;
        let [first_formal, second_formal] = signature.parameters() else {
            return Err("expected two selected formals".into());
        };
        let (borrowed, field_span) =
            self.borrowed_place(first.value, roots, shared.parameter_type())?;
        let consumed = self.local(second.value, roots)?;
        if roots[consumed].ty != own.parameter_type() {
            return Err("consumed root differs from selected parameter type".into());
        }
        let arguments = [
            Argument {
                local: borrowed,
                span: bytes(self.expression(first.value)?.span()),
            },
            Argument {
                local: consumed,
                span: bytes(self.expression(second.value)?.span()),
            },
        ];
        let (op, shared_ty) = if let Some(span) = field_span {
            // 两个根按名义类型编号，字段另占一个 Int 类型位置。
            let ty = types.len();
            types.push(type_class(self.typed, shared.parameter_type())?);
            let field = Field {
                owner: locals[borrowed].ty,
                ty,
                span,
            };
            (
                Op::CallSharedFieldOwn {
                    callee: 0,
                    arguments,
                    field,
                },
                ty,
            )
        } else {
            (
                Op::CallUnit {
                    callee: 0,
                    arguments: arguments.to_vec(),
                },
                locals[borrowed].ty,
            )
        };
        Ok(SourceCall {
            op,
            parameters: vec![
                Parameter {
                    ty: shared_ty,
                    mode: Mode::Shared,
                },
                Parameter {
                    ty: locals[consumed].ty,
                    mode: Mode::Own,
                },
            ],
            parameter_spans: [bytes(first_formal.span()), bytes(second_formal.span())],
        })
    }
}

pub(super) fn project(source: &str, function_name: &str) -> Result<Input, String> {
    project_with_parameters(source, function_name).map(|(input, _)| input)
}

/// 中立参数没有声明区间；用同一快照中被选声明的形参为诊断提供第三个锚点。
pub(super) fn project_with_parameters(
    source: &str,
    function_name: &str,
) -> Result<(Input, [Span; 2]), String> {
    let projection = project_with_prints(source, function_name)?;
    if projection.prints.iter().any(Option::is_some) {
        return Err("this projection cannot retain deinit prints".into());
    }
    Ok((projection.input, projection.parameters))
}

pub(super) struct Projection {
    pub(super) input: Input,
    parameters: [Span; 2],
    /// 按根槽编号保存原始字面量区间。移交和返回值移出不在本函数执行析构。
    pub(super) prints: [Option<Span>; 2],
}

pub(super) fn project_with_prints(source: &str, function_name: &str) -> Result<Projection, String> {
    with_source(source, |ast, names, typed| {
        let decl = function(names, function_name)?;
        let facts = Source {
            ast,
            names,
            typed,
            unit: decl.source_unit(),
        };
        let [first, second, call, tail @ ..] = facts.function_body(decl.id(), 0)? else {
            return Err("expected two root declarations followed by a call".into());
        };
        let (replacement, ret) = match *tail {
            [ret] => (None, ret),
            [assignment, ret] => (Some(assignment), ret),
            _ => return Err("expected an optional root assignment and a return".into()),
        };
        let roots = [facts.root(*first)?, facts.root(*second)?];
        if replacement.is_none() && roots.iter().any(|root| root.mutable) {
            return Err("the single-call replay expects immutable roots".into());
        }
        let distinct = roots[0].ty != roots[1].ty;
        let locals = roots
            .iter()
            .zip([0, usize::from(distinct)])
            .map(|(root, ty)| Local {
                ty,
                mutable: root.mutable,
                scoped: false,
            })
            .collect::<Vec<_>>();
        let call = facts.expr_statement(*call)?;
        let mut types = vec![type_class(typed, roots[0].ty)?];
        if distinct {
            types.push(type_class(typed, roots[1].ty)?);
        }
        let lexical = types.contains(&TypeClass::LexicalResource);
        let selected = facts.call(call, &roots, &locals, &mut types)?;
        if (lexical || replacement.is_some())
            && !matches!(selected.op, Op::CallSharedFieldOwn { .. })
        {
            return Err("lexical roots and root assignments require a field borrow call".into());
        }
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
            || roots[returned].ty != sig.return_type()
        {
            return Err("expected the exact owned result type".into());
        }
        let mut statements = vec![
            Step {
                op: Op::Init(0),
                span: bytes(facts.statement(*first)?.span()),
            },
            Step {
                op: Op::Init(1),
                span: bytes(facts.statement(*second)?.span()),
            },
            Step {
                op: selected.op,
                span: bytes(facts.expression(call)?.span()),
            },
        ];
        if let Some(assignment) = replacement {
            statements.push(facts.replacement(assignment, &roots)?);
        }
        statements.push(Step {
            op: Op::Move(returned),
            span: bytes(facts.expression(*value)?.span()),
        });
        let input = Input {
            source_len: source.len(),
            types,
            locals,
            callees: vec![selected.parameters],
            entry: 0,
            blocks: vec![Block {
                statements,
                edge: Edge::Return,
                span: bytes(facts.statement(ret)?.span()),
            }],
        };
        Ok(Projection {
            input,
            parameters: selected.parameter_spans,
            prints: roots.map(|root| root.print),
        })
    })
}
