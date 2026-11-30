//! 将一个 Boolean 条件下根资源的直接构造、移交和重新初始化投影到正常返回图。
mod call_targets;
mod resource;
mod roots;

use crate::host::{bytes, function, message, with_source};
use koven_offline_kernel::input::{
    Block, Edge, Input, Mode, Op, Parameter, Span, Statement as Step,
};
use lang_frontend::{
    ast::{AstNode, ExpressionId, ItemId, StatementId},
    name_resolution::{
        CompilationUnitNames, DeclarationId, SourceUnitId, SymbolKind, UnitDeclaration,
        UnitReferenceTarget, UnitSymbolId,
    },
    parser::{
        Expression, FunctionBody, FunctionForm, Item, NameMarker, ParameterModeMarker, Statement,
        StringPart, SyntaxAst,
    },
    source::Span as SourceSpan,
    type_checking::{
        BuiltinType, CallableResultSource, CompilationUnitTypes, ParameterMode, UnitCallDescriptor,
        UnitCallTarget, UnitExpressionId, UnitTypeId, UnitTypeRefId,
    },
};
use roots::Slots;

struct Source<'a> {
    ast: &'a SyntaxAst,
    names: &'a CompilationUnitNames,
    typed: &'a CompilationUnitTypes,
    unit: SourceUnitId,
}

impl<'a> Source<'a> {
    fn id(&self, expr: ExpressionId) -> UnitExpressionId {
        UnitExpressionId::new(self.unit, expr)
    }

    fn item(&self, mut item: ItemId) -> Result<&'a Item, String> {
        loop {
            match self.ast.items().get(item).map_err(message)?.payload() {
                Item::Modified { declaration, .. } => item = *declaration,
                payload => return Ok(payload),
            }
        }
    }

    fn expression(&self, expr: ExpressionId) -> Result<&'a AstNode<Expression>, String> {
        self.ast.expressions().get(expr).map_err(message)
    }

    fn statement(&self, id: StatementId) -> Result<&'a AstNode<Statement>, String> {
        self.ast.statements().get(id).map_err(message)
    }

    fn block(&self, id: StatementId) -> Result<&'a [StatementId], String> {
        match self.statement(id)?.payload() {
            Statement::Block { elements } => Ok(elements),
            _ => Err("expected a function block".into()),
        }
    }

    fn expr_statement(&self, id: StatementId) -> Result<ExpressionId, String> {
        match self.statement(id)?.payload() {
            Statement::Expression { expression } => Ok(*expression),
            _ => Err("requires a direct expression statement".into()),
        }
    }

    fn builtin(&self, kind: BuiltinType) -> Result<UnitTypeId, String> {
        self.typed
            .types()
            .builtin(kind)
            .ok_or_else(|| format!("missing {kind:?} type"))
    }

    fn symbol_at(&self, name: SourceSpan, kind: SymbolKind) -> Result<UnitSymbolId, String> {
        self.names.source_units()[self.unit.index()]
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.span() == name && s.kind() == kind)
            .map(|s| UnitSymbolId::new(self.unit, s.id()))
            .ok_or_else(|| format!("missing {kind:?} declaration"))
    }

    fn named_symbol(&self, expr: ExpressionId) -> Result<UnitSymbolId, String> {
        let node = self.expression(expr)?;
        if matches!(node.payload(), Expression::Name)
            && let [r] = self.names.references_at(self.unit, node.span())
            && let UnitReferenceTarget::Symbol(symbol) = r.target()
        {
            return Ok(*symbol);
        }
        Err("expected a resolved direct local name".into())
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
        let arg = call.arguments()[0];
        if matches!(call.target(), UnitCallTarget::External(_))
            && call.prints_line()
            && arg.mode() == ParameterMode::Borrow
            && arg.parameter_type() == self.builtin(BuiltinType::String)?
        {
            Ok(value)
        } else {
            Err("expected the compiler-bound String println".into())
        }
    }

    fn literal_text(&self, expr: ExpressionId) -> Result<(), String> {
        if matches!(self.expression(expr)?.payload(), Expression::String { parts }
            if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        {
            Ok(())
        } else {
            Err("expected a plain string literal".into())
        }
    }

    fn sink(&self, target: DeclarationId, ty: UnitTypeId) -> Result<(), String> {
        let decl = self
            .names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == target)
            .ok_or("missing selected sink")?;
        let (_, block) = self.unary_body(decl, ParameterMode::Value, ty)?;
        for &id in self.block(block)? {
            self.literal_text(self.print_operand(self.expr_statement(id)?)?)?;
        }
        Ok(())
    }
}

fn at_end(span: Span) -> Span {
    Span {
        start: span.end,
        end: span.end,
    }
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

pub(super) fn project_source(source: &str, target: &str) -> Result<Projection, String> {
    with_source(source, |ast, names, typed| {
        let decl = function(names, target)?;
        let facts = Source {
            ast,
            names,
            typed,
            unit: decl.source_unit(),
        };
        let boolean = facts.builtin(BuiltinType::Boolean)?;
        let (guard, body) = facts.unary_body(decl, ParameterMode::Borrow, boolean)?;
        let mut slots = Slots::default();
        let mut before = Vec::new();
        let mut after = Vec::new();
        let mut branch = None;
        for &id in facts.block(body)? {
            if let Statement::Expression { expression } = facts.statement(id)?.payload()
                && let Expression::If {
                    condition,
                    then_branch,
                    else_branch,
                    ..
                } = facts.expression(*expression)?.payload()
            {
                if branch.is_some()
                    || else_branch.is_some()
                    || facts.named_symbol(*condition)? != guard
                    || typed.expression_type(facts.id(*condition)) != Some(boolean)
                {
                    return Err("requires one if on the selected Boolean guard without else".into());
                }
                let arm_node = facts.statement(*then_branch)?;
                let elements = match arm_node.payload() {
                    Statement::ControlBody { elements } => elements.as_slice(),
                    _ => std::slice::from_ref(then_branch),
                };
                let mut arm = Vec::new();
                for &id in elements {
                    facts.project_statement(id, false, &mut slots, &mut arm)?;
                }
                branch = Some((
                    *then_branch,
                    bytes(facts.expression(*condition)?.span()),
                    Block {
                        statements: arm,
                        edge: Edge::Goto(3),
                        span: bytes(arm_node.span()),
                    },
                    at_end(bytes(facts.expression(*expression)?.span())),
                ));
            } else {
                let steps = if branch.is_some() {
                    &mut after
                } else {
                    &mut before
                };
                facts.project_statement(id, true, &mut slots, steps)?;
            }
        }
        let (then_branch, condition, then_block, false_edge) =
            branch.ok_or("missing caller branch")?;
        let expected = facts.source_calls(body, then_branch, &slots)?;
        let (declarations, callees) = slots
            .callees
            .into_iter()
            .map(|(declaration, parameter)| (declaration, vec![parameter]))
            .unzip();
        let input = Input {
            source_len: source.len(),
            entry: 0,
            types: slots.types.into_iter().map(|(_, class)| class).collect(),
            locals: slots.locals.into_iter().map(|(_, local)| local).collect(),
            callees,
            blocks: vec![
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
                    span: at_end(bytes(facts.statement(body)?.span())),
                },
            ],
        };
        Ok(Projection {
            input,
            declarations,
            expected,
        })
    })
}
