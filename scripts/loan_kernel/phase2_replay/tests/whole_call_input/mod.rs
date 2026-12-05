//! 从两个直接构造的根投影调用前移交或调用后赋值、同步 Borrow/Own 调用及返回消费。赋值后可再次调用同一字段函数。
use crate::host::{bytes, function, message, type_class, with_source};
use koven_offline_kernel::input::{
    Argument, Block, Edge, Field, Input, Local, Mode, Op, Parameter, Span, Statement as Step,
    TypeClass,
};
use koven_offline_kernel::{Failure, ownership::check_flow};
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

mod moves;
pub(super) use moves::project_moves;

#[path = "../host/deinit.rs"]
mod deinit;
#[path = "../host/source.rs"]
mod source;
use source::Source;

struct Root {
    mutable: bool,
    symbol: UnitSymbolId,
    ty: UnitTypeId,
    field: UnitSymbolId,
}

struct FieldSpans {
    declaration: Span,
    name: Span,
}

struct FieldUse {
    argument: Argument,
    name: Span,
}

struct Projection {
    input: Input,
    parameters: [Span; 2],
    fields: Vec<FieldUse>,
}

struct SourceCall {
    field_use: Option<FieldUse>,
    op: Op,
    target: DeclarationId,
    shared_ty: usize,
    owned_ty: usize,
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

    fn binding(
        &self,
        statement: StatementId,
    ) -> Result<(UnitSymbolId, bool, ExpressionId), String> {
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
        Ok((symbol, mutable, *initializer))
    }

    fn root(&self, statement: StatementId) -> Result<Root, String> {
        let (symbol, mutable, initializer) = self.binding(statement)?;
        let (ty, field) = self.int_root_constructor(initializer)?;
        if self.typed.symbol_type(symbol) != Some(ty) {
            return Err("constructor differs from the local type".into());
        }
        Ok(Root {
            mutable,
            symbol,
            ty,
            field,
        })
    }

    fn transfer(&self, statement: StatementId, roots: &[Root]) -> Result<(Root, Step), String> {
        let (symbol, mutable, value) = self.binding(statement)?;
        let from = self.local(value, roots)?;
        let source = &roots[from];
        if mutable
            || self.typed.symbol_type(symbol) != Some(source.ty)
            || self.typed.expression_category(self.id(value)) != Some(ExpressionCategory::Place)
        {
            return Err("expected an immutable binding initialized from a same-type root".into());
        }
        // 移交保留名义类型和字段声明。先前消费位置只覆盖右侧名称。
        let root = Root {
            symbol,
            mutable,
            ty: source.ty,
            field: source.field,
        };
        let step = Step {
            op: Op::Transfer {
                from,
                to: roots.len(),
            },
            span: bytes(self.expression(value)?.span()),
        };
        Ok((root, step))
    }

    /// 初始值和替换值共用同一份 nominal 构造及 Int 字面量检查。
    fn int_root_constructor(
        &self,
        expr: ExpressionId,
    ) -> Result<(UnitTypeId, UnitSymbolId), String> {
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
        match (type_class(self.typed, ty)?, members) {
            (TypeClass::PureMoveOnly, []) => {}
            (TypeClass::LexicalResource, [member]) => {
                let descriptor = self
                    .typed
                    .signatures()
                    .declaration(owner)
                    .and_then(|d| d.nominal())
                    .and_then(|n| n.deinit());
                if !deinit::body(self, *member, descriptor)?.is_empty() {
                    return Err("expected an empty resource deinit".into());
                }
            }
            _ => return Err("expected no class members or only an empty deinit".into()),
        }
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
        ))
    }

    fn replacement(&self, statement: StatementId, roots: &[Root]) -> Result<Step, String> {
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
            if self.int_root_constructor(*value)? != (root.ty, root.field) {
                return Err("expected a fresh value of the mutable root's nominal type".into());
            }
            Op::ReplaceFresh(slot)
        };
        Ok(Step {
            op,
            span: bytes(self.statement(statement)?.span()),
        })
    }

    fn local(&self, expr: ExpressionId, roots: &[Root]) -> Result<usize, String> {
        let symbol = self.named_symbol(expr)?;
        if let Some(index) = roots.iter().position(|root| root.symbol == symbol)
            && self.typed.expression_type(self.id(expr)) == Some(roots[index].ty)
        {
            return Ok(index);
        }
        Err("expected a direct name resolving to a projected local".into())
    }

    /// 字段类型用于绑定 Shared 形参；同一投影的 receiver 决定被借用的根槽。
    fn borrowed_place(
        &self,
        expr: ExpressionId,
        roots: &[Root],
        expected: UnitTypeId,
    ) -> Result<(usize, Option<FieldSpans>), String> {
        let Expression::Member {
            receiver,
            name_span,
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
        Ok((
            local,
            Some(FieldSpans {
                declaration: bytes(decl.span()),
                name: bytes(*name_span),
            }),
        ))
    }

    fn call(
        &self,
        expr: ExpressionId,
        roots: &[Root],
        locals: &[Local],
        field_ty: usize,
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
        let (borrowed, field_spans) =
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
        let (op, shared_ty, field_use) = if let Some(sites) = field_spans {
            let field = Field {
                owner: locals[borrowed].ty,
                ty: field_ty,
                span: sites.declaration,
            };
            (
                Op::CallSharedFieldOwn {
                    callee: 0,
                    arguments,
                    field,
                },
                field_ty,
                Some(FieldUse {
                    argument: arguments[0],
                    name: sites.name,
                }),
            )
        } else {
            (
                Op::CallUnit {
                    callee: 0,
                    arguments: arguments.to_vec(),
                },
                locals[borrowed].ty,
                None,
            )
        };
        Ok(SourceCall {
            field_use,
            op,
            target,
            shared_ty,
            owned_ty: locals[consumed].ty,
        })
    }
}

pub(super) fn project(source: &str, function_name: &str) -> Result<Input, String> {
    projection(source, function_name).map(|p| p.input)
}

/// 中立参数没有声明区间；用同一快照中被选声明的形参为诊断提供第三个锚点。
pub(super) fn project_with_parameters(
    source: &str,
    function_name: &str,
) -> Result<(Input, [Span; 2]), String> {
    projection(source, function_name).map(|p| (p.input, p.parameters))
}

/// 保留原始内核结论；仅为同一快照中读取已移出根的字段提供 v1 主区间。
pub(super) fn check_with_field_location(
    source: &str,
    function_name: &str,
) -> Result<(Result<(), Failure>, Option<Span>), String> {
    let projection = projection(source, function_name)?;
    let verdict = check_flow(projection.input);
    let native_primary = match &verdict {
        Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local,
            span,
            ..
        }) => {
            let mut matches = projection
                .fields
                .iter()
                .filter(|field| field.argument.local == *local && field.argument.span == *span);
            match (matches.next(), matches.next()) {
                (Some(field), None) => Some(field.name),
                _ => None,
            }
        }
        _ => None,
    };
    Ok((verdict, native_primary))
}

fn projection(source: &str, function_name: &str) -> Result<Projection, String> {
    with_source(source, |ast, names, typed| {
        let decl = function(names, function_name)?;
        let facts = Source {
            ast,
            names,
            typed,
            unit: decl.source_unit(),
        };
        let [first, second, tail @ ..] = facts.function_body(decl.id(), 0)? else {
            return Err("expected two root declarations followed by a call".into());
        };
        let mut roots = vec![facts.root(*first)?, facts.root(*second)?];
        let mut statements = vec![
            Step {
                op: Op::Init(0),
                span: bytes(facts.statement(*first)?.span()),
            },
            Step {
                op: Op::Init(1),
                span: bytes(facts.statement(*second)?.span()),
            },
        ];
        let (call, replacement, repeat, ret) = match *tail {
            [call, ret] => (call, None, None, ret),
            [binding, call, ret]
                if matches!(
                    facts.statement(binding)?.payload(),
                    Statement::LocalVariable { .. }
                ) =>
            {
                let (root, step) = facts.transfer(binding, &roots)?;
                roots.push(root);
                statements.push(step);
                (call, None, None, ret)
            }
            [call, assignment, ret] => (call, Some(assignment), None, ret),
            [call, assignment, repeat, ret] => (call, Some(assignment), Some(repeat), ret),
            _ => return Err("expected a supported call sequence and a final return".into()),
        };
        if replacement.is_none() && roots.iter().any(|root| root.mutable) {
            return Err("the single-call replay expects immutable roots".into());
        }
        let distinct = roots[0].ty != roots[1].ty;
        // 移交只新增局部槽，其类型一定来自前两个构造之一。
        let locals = roots
            .iter()
            .map(|root| Local {
                ty: usize::from(root.ty != roots[0].ty),
                mutable: root.mutable,
                scoped: false,
            })
            .collect::<Vec<_>>();
        let call = facts.expr_statement(call)?;
        let mut types = vec![type_class(typed, roots[0].ty)?];
        if distinct {
            types.push(type_class(typed, roots[1].ty)?);
        }
        // 每个根的唯一存储字段均已验证为 Int，两个投影共用同一类型槽。
        let field_ty = types.len();
        let selected = facts.call(call, &roots, &locals, field_ty)?;
        if matches!(selected.op, Op::CallSharedFieldOwn { .. }) {
            types.push(type_class(typed, facts.builtin(BuiltinType::Int)?)?);
        } else if types.contains(&TypeClass::LexicalResource) || replacement.is_some() {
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
        let mut fields: Vec<_> = selected.field_use.into_iter().collect();
        statements.push(Step {
            op: selected.op,
            span: bytes(facts.expression(call)?.span()),
        });
        if let Some(assignment) = replacement {
            statements.push(facts.replacement(assignment, &roots)?);
        }
        if let Some(repeat) = repeat {
            let expr = facts.expr_statement(repeat)?;
            let next = facts.call(expr, &roots, &locals, field_ty)?;
            if next.target != selected.target || !matches!(next.op, Op::CallSharedFieldOwn { .. }) {
                return Err("expected a repeated field call to the same declaration".into());
            }
            fields.extend(next.field_use);
            statements.push(Step {
                op: next.op,
                span: bytes(facts.expression(expr)?.span()),
            });
        }
        statements.push(Step {
            op: Op::Move(returned),
            span: bytes(facts.expression(*value)?.span()),
        });
        let signature = typed
            .signatures()
            .declaration(selected.target)
            .and_then(|d| d.callable())
            .ok_or("missing selected source signature")?;
        let [first_formal, second_formal] = signature.parameters() else {
            return Err("expected two selected formals".into());
        };
        let input = Input {
            source_len: source.len(),
            types,
            locals,
            callees: vec![vec![
                Parameter {
                    ty: selected.shared_ty,
                    mode: Mode::Shared,
                },
                Parameter {
                    ty: selected.owned_ty,
                    mode: Mode::Own,
                },
            ]],
            entry: 0,
            blocks: vec![Block {
                statements,
                edge: Edge::Return,
                span: bytes(facts.statement(ret)?.span()),
            }],
        };
        Ok(Projection {
            input,
            parameters: [bytes(first_formal.span()), bytes(second_formal.span())],
            fields,
        })
    })
}
