//! 从两个直接构造的根投影调用前移交或调用后赋值、同步二元调用及返回消费。赋值后可再次调用同一字段函数。
//! 单个 Boolean 形参可把唯一一次字段调用放进省略 else 的 if 臂。
use crate::host::{bytes, function, message, type_class, with_source};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{DeclarationId, SymbolKind, UnitSymbolId},
    parser::{
        AssignmentOperator, CallArgument, ClassifierKind, Expression, FunctionBody, FunctionForm,
        Item, LiteralKind, NameMarker, ParameterModeMarker, Statement, VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode,
        UnitAggregateProjectionReceiver, UnitCallTarget, UnitConstructionTarget, UnitTypeId,
    },
};
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Field, Input, Local, Mode, Op, Parameter, Root as PlaceRoot, Span,
    Statement as Step, TypeClass, ValueParameter,
};
use lang_frontend_kernel::{Failure, ownership::check_flow};

mod locations;
mod moves;
pub(super) use locations::LocatedRejection;
pub(super) use moves::project_moves;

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

struct FieldSpans {
    declaration: Span,
    name: Span,
}

struct FieldUse {
    argument: Argument,
    name: Span,
}

/// 整根独占实参：内核操作数从 `&` 覆盖到根名，前端按失败阶段分别指向标记或根名。
struct ExclusiveUse {
    operand: Span,
    marker: Span,
    name: Span,
    declaration: Span,
}

pub(super) struct Projection {
    pub(super) input: Input,
    /// 按内核 callee 编号保存所选形参的声明区间，均按实参求值顺序排列。
    pub(super) parameters: Vec<[Span; 2]>,
    fields: Vec<FieldUse>,
    /// 按根槽编号保存原始字面量区间；移交得到的根沿用来源实例的打印。
    /// 移交和返回值移出不在本函数执行析构。
    pub(super) prints: Vec<Option<Span>>,
    exclusive: Vec<ExclusiveUse>,
}

struct SourceCall {
    exclusive: Vec<ExclusiveUse>,
    field_use: Option<FieldUse>,
    op: Op,
    target: DeclarationId,
    parameters: [ValueParameter; 2],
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

    /// `if (guard) { call }` 省略 else，臂内只有一次调用。返回调用语句、条件与右花括号区间。
    fn guarded_call(
        &self,
        source: &str,
        id: StatementId,
        guard: UnitSymbolId,
    ) -> Result<(StatementId, Span, Span), String> {
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = self.expression(self.expr_statement(id)?)?.payload()
        else {
            return Err("expected one if without else around the call".into());
        };
        if self.named_symbol(*condition)? != guard
            || self.typed.expression_type(self.id(*condition))
                != Some(self.builtin(BuiltinType::Boolean)?)
        {
            return Err("condition must be the caller's Boolean parameter".into());
        }
        let body = self.statement(*then_branch)?;
        let (Statement::ControlBody { elements }, span) = (body.payload(), body.span()) else {
            return Err("expected a braced control body".into());
        };
        let [call] = elements[..] else {
            return Err("expected exactly one call in the guarded arm".into());
        };
        let braced = source
            .as_bytes()
            .get(span.start()..span.end())
            .is_some_and(|text| text.starts_with(b"{") && text.ends_with(b"}"));
        if !braced {
            return Err("expected a braced control body".into());
        }
        let close = Span {
            start: span.end() - 1,
            end: span.end(),
        };
        Ok((call, bytes(self.expression(*condition)?.span()), close))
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
            VariableKind::BorrowVal(_) | VariableKind::BorrowVar(_) => {
                return Err("expected an owning local".into());
            }
        };
        Ok((symbol, mutable, *initializer))
    }

    fn root(&self, statement: StatementId) -> Result<Root, String> {
        let (symbol, mutable, initializer) = self.binding(statement)?;
        let (ty, field, print) = self.int_root_constructor(initializer)?;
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
        // 移交保留名义类型、字段声明和析构打印。先前消费位置只覆盖右侧名称。
        let root = Root {
            symbol,
            mutable,
            ty: source.ty,
            field: source.field,
            print: source.print,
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
    ) -> Result<(UnitTypeId, UnitSymbolId, Option<Span>), String> {
        let [operand] = self.arguments(expr)? else {
            return Err("expected one constructor argument".into());
        };
        if operand.named_prefix.is_some() || operand.mode_marker.is_some() {
            return Err("expected a positional constructor argument".into());
        }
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
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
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
        let signature = self
            .typed
            .signatures()
            .declaration(target)
            .and_then(|d| d.callable())
            .ok_or("missing selected source signature")?;
        if args.len() != 2 || call.arguments().len() != 2 || signature.parameters().len() != 2 {
            return Err("expected two explicit resolved arguments".into());
        }

        // CallUnit 按源码顺序逐项取得权限。形参索引只用于查找声明，不能重排操作数。
        let mut exclusive = Vec::new();
        let mut bind = |i: usize| -> Result<_, String> {
            let binding = &call.arguments()[i];
            let formal = signature
                .parameters()
                .get(binding.parameter_index())
                .ok_or("missing selected parameter")?;
            if binding.argument_index() != i
                || binding.crosses_thread()
                || binding.mode() != formal.mode()
                || binding.parameter_type() != formal.ty()
            {
                return Err("expected a synchronous argument matching its selected formal".into());
            }
            let value = args[i].value;
            let name = bytes(self.expression(value)?.span());
            let mut span = name;
            let (local, mode, field) = match (binding.mode(), args[i].mode_marker) {
                (ParameterMode::Borrow, None) => {
                    let (local, field) = self.borrowed_place(value, roots, formal.ty())?;
                    (local, Mode::Shared, field)
                }
                (ParameterMode::Value, None) => {
                    let local = self.local(value, roots)?;
                    if roots[local].ty != formal.ty() {
                        return Err("consumed root differs from selected parameter type".into());
                    }
                    (local, Mode::Own, None)
                }
                (ParameterMode::Inout, Some(ParameterModeMarker::Inout(marker))) => {
                    let local = self.local(value, roots)?;
                    if roots[local].ty != formal.ty() {
                        return Err("exclusive root differs from selected parameter type".into());
                    }
                    let symbol = roots[local].symbol;
                    let declaration = self.names.source_units()[symbol.source_unit().index()]
                        .resolution()
                        .symbols()
                        .get(symbol.symbol().index())
                        .ok_or("missing exclusive root declaration")?;
                    let marker = bytes(marker);
                    span.start = marker.start;
                    exclusive.push(ExclusiveUse {
                        operand: span,
                        marker,
                        name,
                        declaration: bytes(declaration.span()),
                    });
                    (local, Mode::Inout, None)
                }
                _ => return Err("expected an argument marker matching the selected mode".into()),
            };
            let ty = if field.is_some() {
                field_ty
            } else {
                locals[local].ty
            };
            let argument = Argument {
                local,
                span,
                field: None,
                element: None,
                receiver: false,
                name: None,
            };
            Ok((
                argument,
                ValueParameter {
                    ty,
                    mode,
                    span: bytes(formal.span()),
                },
                field,
            ))
        };
        let (first, left, first_field) = bind(0)?;
        let (second, right, second_field) = bind(1)?;
        match (left.mode, right.mode) {
            (Mode::Shared, Mode::Own) | (Mode::Own, Mode::Shared) => {}
            (Mode::Inout, _) | (_, Mode::Inout)
                if first_field.is_none() && second_field.is_none() => {}
            _ => return Err("expected Borrow/Own or a whole-root call with Inout".into()),
        }
        let (op, field_use) = match (first_field, second_field) {
            (None, None) => (
                Op::CallUnit {
                    reserved_receiver: false,
                    callee: 0,
                    arguments: vec![first, second],
                },
                None,
            ),
            (Some(sites), None) if args.iter().all(|a| a.named_prefix.is_none()) => {
                let field = Field {
                    owner: locals[first.local].ty,
                    ty: field_ty,
                    span: sites.declaration,
                };
                (
                    Op::CallSharedFieldOwn {
                        callee: 0,
                        arguments: [first, second],
                        field,
                    },
                    Some(FieldUse {
                        argument: first,
                        name: sites.name,
                    }),
                )
            }
            _ => {
                return Err(
                    "expected a positional field borrow followed by an owning argument".into(),
                );
            }
        };
        Ok(SourceCall {
            exclusive,
            field_use,
            op,
            target,
            parameters: [left, right],
        })
    }
}

pub(super) fn project(source: &str, function_name: &str) -> Result<Input, String> {
    without_prints(projection(source, function_name)?).map(|p| p.input)
}

/// 返回的形参声明区间与中立操作数逐项对应，均按实参求值顺序排列。
pub(super) fn project_with_parameters(
    source: &str,
    function_name: &str,
) -> Result<(Input, [Span; 2]), String> {
    without_prints(projection(source, function_name)?).map(|p| (p.input, p.parameters[0]))
}

pub(super) fn project_without_prints(
    source: &str,
    function_name: &str,
) -> Result<Projection, String> {
    without_prints(projection(source, function_name)?)
}

/// 不保留打印位置的旧入口继续拒绝有打印的析构体。
fn without_prints(projection: Projection) -> Result<Projection, String> {
    if projection.prints.iter().any(Option::is_some) {
        return Err("this projection cannot retain deinit prints".into());
    }
    Ok(projection)
}

pub(super) fn project_with_prints(source: &str, function_name: &str) -> Result<Projection, String> {
    projection(source, function_name)
}

/// 保留原始内核结论；仅为同一快照中读取已移出根的字段提供 v1 主区间。
pub(super) fn check_with_field_location(
    source: &str,
    function_name: &str,
) -> Result<(Result<(), Failure>, Option<Span>), String> {
    let projection = without_prints(projection(source, function_name)?)?;
    let verdict = check_flow(projection.input);
    let native_primary = match &verdict {
        Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local,
            span,
            ..
        }) => field_name(&projection.fields, *local, *span),
        _ => None,
    };
    Ok((verdict, native_primary))
}

/// 第二个调用点的形参序列不同于首次调用时，改用新增的 callee 编号。
fn set_callee(op: &mut Op, index: usize) {
    if let Op::CallUnit { callee, .. } | Op::CallSharedFieldOwn { callee, .. } = op {
        *callee = index;
    }
}

fn field_name(fields: &[FieldUse], local: usize, span: Span) -> Option<Span> {
    let mut matches = fields
        .iter()
        .filter(|field| field.argument.local == local && field.argument.span == span);
    match (matches.next(), matches.next()) {
        (Some(field), None) => Some(field.name),
        _ => None,
    }
}

pub(super) fn projection(source: &str, function_name: &str) -> Result<Projection, String> {
    with_source(source, |ast, names, typed| {
        let decl = function(names, function_name)?;
        let facts = Source {
            ast,
            names,
            typed,
            unit: decl.source_unit(),
        };
        let sig = typed
            .signatures()
            .declaration(decl.id())
            .and_then(|decl| decl.callable())
            .ok_or("missing caller signature")?;
        let guard = match sig.parameters() {
            [] => None,
            [formal]
                if formal.mode() == ParameterMode::Borrow
                    && formal.ty() == facts.builtin(BuiltinType::Boolean)? =>
            {
                Some(formal.symbol().ok_or("missing Boolean parameter binding")?)
            }
            _ => return Err("expected zero parameters or one Boolean guard".into()),
        };
        let [first, second, tail @ ..] = facts.function_body(decl.id(), sig.parameters().len())?
        else {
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
        let mut arm = None;
        let (call, replacement, repeat, ret) = match *tail {
            [guarded, ret] if let Some(guard) = guard => {
                let (call, condition, close) = facts.guarded_call(source, guarded, guard)?;
                arm = Some((condition, close));
                (call, None, None, ret)
            }
            _ if guard.is_some() => {
                return Err("a guarded caller allows only one guarded call before return".into());
            }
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
            [call, assignment, ret]
                if matches!(
                    facts
                        .expression(facts.expr_statement(assignment)?)?
                        .payload(),
                    Expression::Assignment { .. }
                ) =>
            {
                (call, Some(assignment), None, ret)
            }
            [call, repeat, ret] => (call, None, Some(repeat), ret),
            [call, assignment, repeat, ret] => (call, Some(assignment), Some(repeat), ret),
            _ => return Err("expected a supported call sequence and a final return".into()),
        };
        let distinct = roots[0].ty != roots[1].ty;
        // 移交只新增局部槽，其类型一定来自前两个构造之一。
        let locals = roots
            .iter()
            .map(|root| Local {
                ty: usize::from(root.ty != roots[0].ty),
                mutable: root.mutable,
                scoped: false,
                root: PlaceRoot::Owned,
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
        // 独占调用只覆盖两个直接构造的根；可变根仅用于独占借用或赋值。
        if !selected.exclusive.is_empty() {
            if roots.len() != 2 {
                return Err("expected two direct pure roots and one exclusive call".into());
            }
        } else if replacement.is_none() && roots.iter().any(|root| root.mutable) {
            return Err("the single-call replay expects immutable roots".into());
        }
        if matches!(selected.op, Op::CallSharedFieldOwn { .. }) {
            types.push(type_class(typed, facts.builtin(BuiltinType::Int)?)?);
        } else if arm.is_some() {
            return Err("the guarded arm requires a field borrow call".into());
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
        if sig.result_source() != CallableResultSource::Owned
            || roots[returned].ty != sig.return_type()
        {
            return Err("expected the exact owned result type".into());
        }
        // 同一声明的两次调用可能以相反顺序传参。顺序不同时第二个调用点使用自己的形参序列。
        let mut exclusive = selected.exclusive;
        let mut calls = vec![selected.parameters];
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
            let mut next = facts.call(expr, &roots, &locals, field_ty)?;
            if next.target != selected.target {
                return Err("expected both calls to select the same declaration".into());
            }
            // 相邻调用只覆盖整根独占。原有字段回放仍要求两次调用之间有赋值。
            if replacement.is_none() {
                if next.exclusive.is_empty() {
                    return Err("adjacent calls require a whole-root Inout argument".into());
                }
            } else if next.field_use.is_none() {
                return Err("expected a repeated field call".into());
            }
            let sequence = |call: &[ValueParameter; 2]| call.map(|p| (p.ty, p.mode, p.span));
            if sequence(&next.parameters) != sequence(&calls[0]) {
                set_callee(&mut next.op, calls.len());
                calls.push(next.parameters);
            }
            exclusive.extend(next.exclusive);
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
        let mut input = Input {
            source_len: source.len(),
            types,
            locals,
            callees: calls
                .iter()
                .map(|call| {
                    call.map(|p| Parameter {
                        ty: p.ty,
                        mode: p.mode,
                    })
                    .to_vec()
                })
                .collect(),
            entry: 0,
            blocks: vec![],
        };
        let exit = bytes(facts.statement(ret)?.span());
        input.blocks = match arm {
            None => vec![Block {
                statements,
                edge: Edge::Return,
                span: exit,
            }],
            // 入口按条件分支；调用臂在右花括号处汇入返回块，省略的假臂直接到达返回块。
            Some((condition, close)) => {
                let returned = statements.pop().ok_or("missing return step")?;
                let call = statements.pop().ok_or("missing guarded call")?;
                vec![
                    Block {
                        statements,
                        edge: Edge::Branch(1, 2),
                        span: condition,
                    },
                    Block {
                        statements: vec![call],
                        edge: Edge::Goto(2),
                        span: close,
                    },
                    Block {
                        statements: vec![returned],
                        edge: Edge::Return,
                        span: exit,
                    },
                ]
            }
        };
        Ok(Projection {
            input,
            parameters: calls.iter().map(|call| call.map(|p| p.span)).collect(),
            fields,
            prints: roots.iter().map(|root| root.print).collect(),
            exclusive,
        })
    })
}
