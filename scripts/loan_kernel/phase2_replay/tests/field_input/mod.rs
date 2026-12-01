//! 单文件 Phase 2 测试宿主。按所选函数的语句顺序提交普通字段值用途。
use koven_offline_kernel::{
    field_values::{Field, Input, ValueParameter, ValueUse},
    input::{Mode, Span, TypeClass},
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_unit_names},
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::{CompilationUnitNames, SymbolKind, UnitReferenceTarget, UnitSymbolId},
    parser::{Expression, FunctionBody, FunctionForm, Item, Statement, SyntaxAst, VariableKind},
    source::{SourceMap, Span as SourceSpan},
    type_checking::{
        BuiltinType, CompilationUnitTypes, Copyability, ParameterMode,
        UnitAggregateProjectionReceiver, UnitCallTarget, UnitCallableInstanceKey, UnitExpressionId,
        UnitTypeId, UnitTypeRefId, check_compilation_unit_types, standard_environments,
    },
};

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn bytes(span: SourceSpan) -> Span {
    Span {
        start: span.start(),
        end: span.end(),
    }
}

fn intern<K: PartialEq, V>(rows: &mut Vec<(K, V)>, key: K, value: V) -> usize {
    rows.iter()
        .position(|(existing, _)| *existing == key)
        .unwrap_or_else(|| {
            rows.push((key, value));
            rows.len() - 1
        })
}

fn body(ast: &SyntaxAst, mut item: ItemId) -> Result<&[StatementId], String> {
    let block = loop {
        match ast.items().get(item).map_err(message)?.payload() {
            Item::Modified { declaration, .. } => item = *declaration,
            Item::Function {
                form:
                    FunctionForm::ImplicitUnitBlock(block)
                    | FunctionForm::Explicit {
                        body: FunctionBody::Block(block),
                        ..
                    },
                extension_receiver: None,
                ..
            } => break *block,
            _ => return Err("requires an ordinary function with a block body".into()),
        }
    };
    match ast.statements().get(block).map_err(message)?.payload() {
        Statement::Block { elements } => Ok(elements),
        _ => Err("expected a function block".into()),
    }
}

struct Replay<'a> {
    ast: &'a SyntaxAst,
    names: &'a CompilationUnitNames,
    typed: &'a CompilationUnitTypes,
    root: UnitSymbolId,
    unit_type: UnitTypeId,
    types: Vec<(UnitTypeId, TypeClass)>,
    fields: Vec<(UnitSymbolId, Field)>,
    parameters: Vec<((UnitSymbolId, &'a UnitCallableInstanceKey), ValueParameter)>,
}

impl Replay<'_> {
    fn type_index(&mut self, ty: UnitTypeId) -> Result<usize, String> {
        let class = match self.typed.copyability(ty) {
            Copyability::Copyable => TypeClass::Copyable,
            Copyability::MoveOnly => match self.typed.is_resource_type(ty) {
                Some(true) => TypeClass::LexicalResource,
                Some(false) => TypeClass::PureMoveOnly,
                None => return Err("unresolved MoveOnly resource classification".into()),
            },
            _ => return Err("unresolved value type".into()),
        };
        Ok(intern(&mut self.types, ty, class))
    }

    fn statement_call(&self, statement: StatementId) -> Result<ExpressionId, String> {
        match self
            .ast
            .statements()
            .get(statement)
            .map_err(message)?
            .payload()
        {
            Statement::Expression { expression } => Ok(*expression),
            Statement::LocalVariable { declaration } => {
                let Item::Variable {
                    kind: VariableKind::Val,
                    type_ref,
                    initializer,
                    ..
                } = self
                    .ast
                    .items()
                    .get(*declaration)
                    .map_err(message)?
                    .payload()
                else {
                    return Err("requires an immutable local val".into());
                };
                if let Some(annotation) = type_ref
                    && self
                        .typed
                        .type_ref_type(UnitTypeRefId::new(self.root.source_unit(), *annotation))
                        != Some(self.unit_type)
                {
                    return Err("local val must bind a Unit result".into());
                }
                Ok(*initializer)
            }
            _ => Err("requires straight-line call statements".into()),
        }
    }

    fn require_root(&self, expr: ExpressionId) -> Result<(), String> {
        let node = self.ast.expressions().get(expr).map_err(message)?;
        let references = self
            .names
            .references_at(self.root.source_unit(), node.span());
        if matches!(node.payload(), Expression::Name)
            && matches!(references, [reference] if reference.target() == &UnitReferenceTarget::Symbol(self.root))
        {
            Ok(())
        } else {
            Err("operand must use the selected Own parameter as its root".into())
        }
    }

    fn operand(
        &mut self,
        expr: ExpressionId,
        owner: usize,
    ) -> Result<(Option<usize>, Span), String> {
        let unit = self.root.source_unit();
        let node = self.ast.expressions().get(expr).map_err(message)?;
        match node.payload() {
            Expression::Name => {
                self.require_root(expr)?;
                Ok((None, bytes(node.span())))
            }
            Expression::Member {
                receiver,
                name_span,
                safe: false,
                ..
            } => {
                self.require_root(*receiver)?;
                let projection = self
                    .typed
                    .aggregate_projection(UnitExpressionId::new(unit, expr))
                    .ok_or("missing resolved field projection")?;
                if projection.receiver()
                    != UnitAggregateProjectionReceiver::Expression(UnitExpressionId::new(
                        unit, *receiver,
                    ))
                {
                    return Err("field projection receiver mismatch".into());
                }
                let field = projection.field();
                let symbol = self.names.source_units()[field.source_unit().index()]
                    .resolution()
                    .symbols()
                    .get(field.symbol().index())
                    .ok_or("missing field symbol")?;
                if symbol.kind() != SymbolKind::Field {
                    return Err("requires an ordinary constructor field".into());
                }
                let ty = self.type_index(projection.ty())?;
                let index = intern(
                    &mut self.fields,
                    field,
                    Field {
                        owner,
                        ty,
                        span: bytes(symbol.span()),
                    },
                );
                Ok((Some(index), bytes(*name_span)))
            }
            _ => Err("requires a whole value or a single ordinary field".into()),
        }
    }

    fn value_use(&mut self, expr: ExpressionId, owner: usize) -> Result<ValueUse, String> {
        let unit = self.root.source_unit();
        let node = self.ast.expressions().get(expr).map_err(message)?;
        let Expression::Call {
            callee, arguments, ..
        } = node.payload()
        else {
            return Err("requires a direct top-level call".into());
        };
        let call = self
            .typed
            .call(UnitExpressionId::new(unit, expr))
            .ok_or("missing resolved call")?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return Err("requires a top-level source function".into());
        };
        if call.receiver().is_some()
            || !matches!(
                self.ast
                    .expressions()
                    .get(*callee)
                    .map_err(message)?
                    .payload(),
                Expression::Name
            )
        {
            return Err("requires a direct call without a receiver".into());
        }
        if call.return_type() != self.unit_type {
            return Err("call must return Unit".into());
        }
        let ([argument], [actual]) = (call.arguments(), arguments.as_slice()) else {
            return Err("requires a single argument".into());
        };
        if argument.mode() != ParameterMode::Value {
            return Err("selected parameter must be Own".into());
        }
        let parameter = self
            .typed
            .signatures()
            .declaration(target)
            .and_then(|d| d.callable())
            .and_then(|c| c.parameters().get(argument.parameter_index()))
            .ok_or("missing selected parameter")?;
        let symbol = parameter.symbol().ok_or("missing parameter symbol")?;
        let value = actual.value;
        if self
            .typed
            .expression_type(UnitExpressionId::new(unit, value))
            != Some(argument.parameter_type())
        {
            return Err("operand and instantiated parameter must have the same type".into());
        }
        let (field, span) = self.operand(value, owner)?;
        let ty = self.type_index(argument.parameter_type())?;
        let parameter = intern(
            &mut self.parameters,
            (symbol, call.instance()),
            ValueParameter {
                ty,
                mode: Mode::Own,
                span: bytes(parameter.span()),
            },
        );
        Ok(ValueUse {
            field,
            parameter,
            span,
        })
    }
}

pub(super) fn from_source(source: &str, function: &str) -> Result<Input, String> {
    let mut sources = SourceMap::new();
    let id = sources
        .add_source("field-replay.ko", source)
        .map_err(message)?;
    let (name_env, type_env) = standard_environments();
    let snap = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        name_env,
    )
    .map_err(message)?;
    let [parsed] = snap.parsed_files() else {
        return Err("requires a single source file".into());
    };
    if !parsed.diagnostics().is_empty() {
        return Err(format!("syntax diagnostics: {:?}", parsed.diagnostics()));
    }
    let names = snap.names();
    if !names.diagnostics().is_empty() {
        return Err(format!("source diagnostics: {:?}", names.diagnostics()));
    }
    let typed = check_compilation_unit_types(
        snap.sources(),
        &snap.inputs(),
        snap.validated_names().ok_or("names did not validate")?,
        &type_env,
    )
    .map_err(message)?;
    if !typed.diagnostics().is_empty() {
        return Err(format!("type diagnostics: {:?}", typed.diagnostics()));
    }
    let validated = typed
        .validate()
        .map_err(|_| "incomplete basic Phase 2 facts")?;
    let typed = validated.types();

    let mut candidates = names
        .index()
        .declarations()
        .iter()
        .filter(|d| d.kind() == SymbolKind::Function && d.name() == function);
    let decl = candidates
        .next()
        .ok_or_else(|| format!("missing function {function}"))?;
    if candidates.next().is_some() {
        return Err(format!("ambiguous function {function}"));
    }
    let signature = typed
        .signatures()
        .declaration(decl.id())
        .and_then(|d| d.callable())
        .ok_or("missing function signature")?;
    let unit_type = typed
        .types()
        .builtin(BuiltinType::Unit)
        .ok_or("missing Unit type")?;
    let [param] = signature.parameters() else {
        return Err("requires a single Own root parameter".into());
    };
    if param.mode() != ParameterMode::Value
        || typed.copyability(param.ty()) != Copyability::MoveOnly
    {
        return Err("requires a MoveOnly Own root parameter".into());
    }
    if signature.return_type() != unit_type || !signature.type_parameters().is_empty() {
        return Err("requires a concrete Unit-returning function".into());
    }
    let root = param.symbol().ok_or("missing root parameter symbol")?;
    let ast = parsed.ast();
    let mut replay = Replay {
        ast,
        names,
        typed,
        root,
        unit_type,
        types: vec![],
        fields: vec![],
        parameters: vec![],
    };
    let owner = replay.type_index(param.ty())?;
    let mut uses = Vec::new();
    for &statement in body(ast, decl.root())? {
        let expr = replay.statement_call(statement)?;
        uses.push(replay.value_use(expr, owner)?);
    }
    Ok(Input {
        source_len: source.len(),
        owner,
        uses,
        types: replay.types.into_iter().map(|(_, value)| value).collect(),
        fields: replay.fields.into_iter().map(|(_, value)| value).collect(),
        parameters: replay
            .parameters
            .into_iter()
            .map(|(_, value)| value)
            .collect(),
    })
}
