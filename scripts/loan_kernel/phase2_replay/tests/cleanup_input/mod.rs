//! 从已验证的 Phase 2 事实投影根槽移交、重初始化或嵌套词法域退出。
mod call_targets;
mod counted;
mod output;
mod resource;
mod roots;
mod scoped;
#[path = "../host/source.rs"]
mod source;

pub(super) use counted::counted_from_source;
pub(super) use scoped::{scoped_from_source, scoped_main_output_literals, scoped_output_literals};
use source::Source;

use crate::host::{bytes, function, function_in_source, with_source_at};
use koven_offline_kernel::input::{
    Block, Edge, Input, Mode, Op, Parameter, Span, Statement as Step,
};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{DeclarationId, SymbolKind, UnitDeclaration, UnitSymbolId},
    parser::{
        Expression, FunctionBody, FunctionForm, Item, NameMarker, ParameterModeMarker, Statement,
        StringPart,
    },
    type_checking::{
        BuiltinType, CallableResultSource, ParameterMode, UnitCallDescriptor, UnitCallTarget,
        UnitTypeId, UnitTypeRefId,
    },
};
use roots::Slots;

impl<'a> Source<'a> {
    fn control_arm<'s>(&'s self, id: &'s StatementId) -> Result<(&'s [StatementId], Span), String> {
        let node = self.statement(*id)?;
        let elements = match node.payload() {
            Statement::ControlBody { elements } => elements.as_slice(),
            _ => std::slice::from_ref(id),
        };
        Ok((elements, bytes(node.span())))
    }

    fn is_guard(&self, condition: ExpressionId, guard: UnitSymbolId) -> Result<bool, String> {
        Ok(self.named_symbol(condition)? == guard
            && self.typed.expression_type(self.id(condition))
                == Some(self.builtin(BuiltinType::Boolean)?))
    }

    /// caller 与 sink 都必须是已解析、非泛型、单形参的顶层 Unit 块函数。
    fn unary_body(
        &self,
        decl: &UnitDeclaration,
        mode: ParameterMode,
        ty: UnitTypeId,
    ) -> Result<(UnitSymbolId, StatementId), String> {
        let signature = self
            .typed
            .signatures()
            .declaration(decl.id())
            .and_then(|d| d.callable())
            .ok_or("missing callable signature")?;
        let (parameter, block) = match self.item(decl.root())? {
            Item::Function {
                extension_receiver: None,
                type_parameters,
                parameters,
                form:
                    FunctionForm::ImplicitUnitBlock(block)
                    | FunctionForm::Explicit {
                        result_source: None,
                        body: FunctionBody::Block(block),
                        ..
                    },
                ..
            } if type_parameters.is_empty() && parameters.len() == 1 => (&parameters[0], *block),
            _ => return Err("expected a concrete unary block function".into()),
        };
        let [formal] = signature.parameters() else {
            return Err("expected a single formal".into());
        };
        let NameMarker::Present(name) = parameter.name else {
            return Err("missing parameter name".into());
        };
        let symbol = self.symbol_at(name, SymbolKind::ValueParameter)?;
        let expected_mode = match parameter.mode_marker {
            None | Some(ParameterModeMarker::Borrow(_)) => ParameterMode::Borrow,
            Some(ParameterModeMarker::Own(_)) => ParameterMode::Value,
            Some(ParameterModeMarker::Inout(_)) => ParameterMode::Inout,
        };
        if decl.source_unit() != self.unit
            || signature.receiver().is_some()
            || !signature.type_parameters().is_empty()
            || signature.return_type() != self.builtin(BuiltinType::Unit)?
            || signature.result_source() != CallableResultSource::Owned
            || expected_mode != mode
            || formal.mode() != mode
            || formal.ty() != ty
            || formal.symbol() != Some(symbol)
            || formal.span() != parameter.span
            || self.typed.symbol_type(symbol) != Some(ty)
            || self
                .typed
                .type_ref_type(UnitTypeRefId::new(self.unit, parameter.type_ref))
                != Some(ty)
        {
            return Err("function parameter or result differs from the selected contract".into());
        }
        Ok((symbol, block))
    }

    fn direct_operand(&self, expr: ExpressionId) -> Result<ExpressionId, String> {
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = self.expression(expr)?.payload()
        else {
            return Err("expected a direct unary call".into());
        };
        let [arg] = arguments.as_slice() else {
            return Err("expected one positional argument".into());
        };
        if !matches!(self.expression(*callee)?.payload(), Expression::Name)
            || !type_arguments.is_empty()
            || arg.named_prefix.is_some()
            || arg.mode_marker.is_some()
            || arg.span != self.expression(arg.value)?.span()
        {
            return Err("expected a positional direct call without a mode or type argument".into());
        }
        Ok(arg.value)
    }

    fn unary_call(
        &self,
        expr: ExpressionId,
    ) -> Result<(&'a UnitCallDescriptor, ExpressionId), String> {
        let value = self.direct_operand(expr)?;
        let call = self
            .typed
            .call(self.id(expr))
            .ok_or("missing selected call")?;
        let [arg] = call.arguments() else {
            return Err("expected one resolved argument".into());
        };
        if call.receiver().is_some()
            || call.aborts()
            || arg.crosses_thread()
            || !call.instance().type_arguments().is_empty()
            || call.result_source() != CallableResultSource::Owned
            || call.return_type() != self.builtin(BuiltinType::Unit)?
            || self.typed.expression_type(self.id(expr)) != Some(call.return_type())
            || arg.argument_index() != 0
            || arg.parameter_index() != 0
            || self.typed.expression_type(self.id(value)) != Some(arg.parameter_type())
        {
            return Err("expected a resolved synchronous unary Unit call".into());
        }
        Ok((call, value))
    }

    fn print_operand(&self, expr: ExpressionId) -> Result<ExpressionId, String> {
        let (call, value) = self.unary_call(expr)?;
        if self.is_string_print(call)? {
            Ok(value)
        } else {
            Err("expected the compiler-bound String println".into())
        }
    }

    fn is_string_print(&self, call: &UnitCallDescriptor) -> Result<bool, String> {
        let [arg] = call.arguments() else {
            return Ok(false);
        };
        Ok(matches!(call.target(), UnitCallTarget::External(_))
            && call.prints_line()
            && arg.mode() == ParameterMode::Borrow
            && arg.parameter_type() == self.builtin(BuiltinType::String)?)
    }

    fn literal_text(&self, expr: ExpressionId) -> Result<Span, String> {
        let node = self.expression(expr)?;
        if matches!(node.payload(), Expression::String { parts }
            if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        {
            Ok(bytes(node.span()))
        } else {
            Err("expected a plain string literal".into())
        }
    }

    fn sink(&self, target: DeclarationId, ty: UnitTypeId) -> Result<Vec<Span>, String> {
        let decl = self
            .names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == target)
            .ok_or("missing selected sink")?;
        let (_, block) = self.unary_body(decl, ParameterMode::Value, ty)?;
        self.block(block)?
            .iter()
            .map(|&id| self.literal_text(self.print_operand(self.expr_statement(id)?)?))
            .collect()
    }
}

fn at_end(span: Span) -> Span {
    Span {
        start: span.end,
        end: span.end,
    }
}

fn with_guarded_body<T>(
    source: &str,
    entry_path: Option<&std::path::Path>,
    target: &str,
    project: impl FnOnce(&Source<'_>, DeclarationId, UnitSymbolId, StatementId) -> Result<T, String>,
) -> Result<T, String> {
    with_unary_body(source, entry_path, target, BuiltinType::Boolean, project)
}

fn with_unary_body<T>(
    source: &str,
    entry_path: Option<&std::path::Path>,
    target: &str,
    parameter: BuiltinType,
    project: impl FnOnce(&Source<'_>, DeclarationId, UnitSymbolId, StatementId) -> Result<T, String>,
) -> Result<T, String> {
    with_source_at(source, entry_path, |ast, names, typed| {
        let decl = match entry_path {
            Some(_) => function_in_source(names, ast.source_id(), target)?,
            None => function(names, target)?,
        };
        let facts = Source {
            ast,
            names,
            typed,
            unit: decl.source_unit(),
        };
        let ty = facts.builtin(parameter)?;
        let (symbol, body) = facts.unary_body(decl, ParameterMode::Borrow, ty)?;
        project(&facts, decl.id(), symbol, body)
    })
}

pub(super) fn from_source(source: &str, target: &str) -> Result<Input, String> {
    project_source(source, target)?.verify()
}

/// 候选可被负例改写；槽号对应的原声明和按源码区间独立收集的期望保留在宿主。
pub(super) struct Projection {
    pub(super) input: Input,
    declarations: Vec<DeclarationId>,
    expected: call_targets::SourceCalls,
}

impl Projection {
    pub(super) fn verify(self) -> Result<Input, String> {
        self.expected.verify(&self.input, &self.declarations)?;
        Ok(self.input)
    }
}

/// 返回尚未核对调用目标的候选，供负例改写后再调用 `verify`。
pub(super) fn project_source(source: &str, target: &str) -> Result<Projection, String> {
    with_guarded_body(source, None, target, |facts, _, guard, body| {
        Ok(guarded_projection(facts, guard, body, source.len())?.0)
    })
}

pub(super) fn guarded_main_output_literals(
    source: &str,
    path: &std::path::Path,
    target: &str,
) -> Result<Vec<Span>, String> {
    scoped::main_output(source, path, target, guarded_body, false)
}

/// 入口可在 Boolean 调用之间执行已验证的零参数直线 Unit 调用。
pub(super) fn replacement_main_output_literals(
    source: &str,
    path: &std::path::Path,
    target: &str,
) -> Result<Vec<Span>, String> {
    scoped::main_output(source, path, target, guarded_body, true)
}

/// 将函数尾部的显式 Unit return 或自然结束作为同一个正常出口。
fn normal_statements<'a>(
    facts: &Source<'a>,
    body: StatementId,
) -> Result<(&'a [StatementId], Span), String> {
    let statements = facts.block(body)?;
    Ok(
        if let [prefix @ .., tail] = statements
            && let Statement::Expression { expression } = facts.statement(*tail)?.payload()
            && let Expression::Return {
                keyword_span,
                value: None,
            } = facts.expression(*expression)?.payload()
        {
            (prefix, bytes(*keyword_span))
        } else {
            (statements, at_end(bytes(facts.statement(body)?.span())))
        },
    )
}

fn guarded_body(
    facts: &Source<'_>,
    guard: UnitSymbolId,
    body: StatementId,
    source_len: usize,
) -> Result<(Input, output::Outputs), String> {
    let (projection, outputs) = guarded_projection(facts, guard, body, source_len)?;
    Ok((projection.verify()?, outputs))
}

fn guarded_projection(
    facts: &Source<'_>,
    guard: UnitSymbolId,
    body: StatementId,
    source_len: usize,
) -> Result<(Projection, output::Outputs), String> {
    let mut slots = Slots::default();
    let mut outputs = output::Outputs::default();
    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut branch = None;
    let (statements, exit) = normal_statements(facts, body)?;
    for &id in statements {
        if let Statement::Expression { expression } = facts.statement(id)?.payload()
            && let Expression::If {
                condition,
                then_branch,
                else_branch,
                ..
            } = facts.expression(*expression)?.payload()
        {
            if branch.is_some() || !facts.is_guard(*condition, guard)? {
                return Err("requires one if on the selected Boolean guard".into());
            }
            let (elements, then_span) = facts.control_arm(then_branch)?;
            let mut arm = Vec::new();
            for &id in elements {
                facts.project_statement(id, false, &mut slots, 1, &mut arm, &mut outputs)?;
            }
            let false_span = if let Some(id) = else_branch {
                let (elements, span) = facts.control_arm(id)?;
                match elements {
                    [] => {}
                    [print] => {
                        let operand = facts.print_operand(facts.expr_statement(*print)?)?;
                        let literal = facts.literal_text(operand)?;
                        outputs.prints.entry(2).or_default().push((0, literal));
                    }
                    _ => return Err("else requires an empty arm or one literal println".into()),
                }
                span
            } else {
                at_end(bytes(facts.expression(*expression)?.span()))
            };
            branch = Some((
                *then_branch,
                bytes(facts.expression(*condition)?.span()),
                Block {
                    statements: arm,
                    edge: Edge::Goto(3),
                    span: then_span,
                },
                false_span,
            ));
        } else {
            let (block, steps) = if branch.is_some() {
                (3, &mut after)
            } else {
                (0, &mut before)
            };
            facts.project_statement(id, true, &mut slots, block, steps, &mut outputs)?;
        }
    }
    let (then_branch, condition, then_block, false_edge) = branch.ok_or("missing caller branch")?;
    let expected = facts.source_calls(body, then_branch, &slots)?;
    let declarations = slots.declarations();
    let input = slots.into_input(
        source_len,
        vec![
            Block {
                statements: before,
                edge: Edge::Branch(1, 2),
                span: condition,
            },
            then_block,
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: false_edge,
            },
            Block {
                statements: after,
                edge: Edge::Return,
                span: exit,
            },
        ],
    );
    Ok((
        Projection {
            input,
            declarations,
            expected,
        },
        outputs,
    ))
}
