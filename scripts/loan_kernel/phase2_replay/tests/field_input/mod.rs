//! 单文件 Phase 2 测试宿主。按所选函数的语句顺序提交普通字段值用途。
#[path = "../host/main_output.rs"]
mod main_output;
#[path = "../host/print.rs"]
mod print;
#[path = "../cleanup_input/resource.rs"]
mod resource;
#[path = "../host/resource_constructor.rs"]
mod resource_constructor;
#[path = "../host/source.rs"]
mod source;
pub(crate) mod structural;
use crate::host::{bytes, function, message, type_class, with_source};
use koven_offline_kernel::{
    field_values::{Field, Input, ValueParameter, ValueUse},
    input::{Mode, Span, TypeClass},
};
use lang_frontend::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::{
        CompilationUnitNames, SourceUnitId, SymbolKind, UnitDeclaration, UnitSymbolId,
    },
    parser::{Expression, FunctionBody, FunctionForm, Item, Statement, SyntaxAst, VariableKind},
    type_checking::{
        BuiltinType, CompilationUnitTypes, Copyability, ParameterMode,
        UnitAggregateProjectionReceiver, UnitCallDescriptor, UnitCallTarget,
        UnitCallableInstanceKey, UnitCallableSignature, UnitExpressionId, UnitTypeId,
        UnitTypeRefId,
    },
};
use source::Source;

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
    unit: SourceUnitId,
    root: Option<(UnitSymbolId, UnitTypeId)>,
    unit_type: UnitTypeId,
    types: Vec<(UnitTypeId, TypeClass)>,
    fields: Vec<(UnitSymbolId, Field)>,
    parameters: Vec<((UnitSymbolId, &'a UnitCallableInstanceKey), ValueParameter)>,
}

struct ProjectedField {
    symbol: UnitSymbolId,
    ty: UnitTypeId,
    declaration: Span,
    member: Span,
}

struct ResolvedValue<'a> {
    expression: ExpressionId,
    ty: UnitTypeId,
    symbol: UnitSymbolId,
    instance: &'a UnitCallableInstanceKey,
    parameter: Span,
}

impl<'a> Replay<'a> {
    fn type_index(&mut self, ty: UnitTypeId) -> Result<usize, String> {
        let class = type_class(self.typed, ty)?;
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
                        .type_ref_type(UnitTypeRefId::new(self.unit, *annotation))
                        != Some(self.unit_type)
                {
                    return Err("local val must bind a Unit result".into());
                }
                Ok(*initializer)
            }
            _ => Err("requires straight-line call statements".into()),
        }
    }

    fn source(&self) -> Source<'a> {
        Source {
            ast: self.ast,
            names: self.names,
            typed: self.typed,
            unit: self.unit,
        }
    }

    fn name(&self, expr: ExpressionId) -> Result<UnitSymbolId, String> {
        self.source().named_symbol(expr)
    }

    fn require_root(&self, expr: ExpressionId) -> Result<(), String> {
        if Some(self.name(expr)?) != self.root.map(|(symbol, _)| symbol) {
            return Err("operand must use the selected Own parameter as its root".into());
        }
        Ok(())
    }

    fn projected_field(&self, expr: ExpressionId) -> Result<ProjectedField, String> {
        let unit = self.unit;
        let node = self.ast.expressions().get(expr).map_err(message)?;
        let Expression::Member {
            receiver,
            name_span,
            safe: false,
            ..
        } = node.payload()
        else {
            return Err("requires a single ordinary field".into());
        };
        self.require_root(*receiver)?;
        let projection = self
            .typed
            .aggregate_projection(UnitExpressionId::new(unit, expr))
            .ok_or("missing resolved field projection")?;
        if projection.receiver()
            != UnitAggregateProjectionReceiver::Expression(UnitExpressionId::new(unit, *receiver))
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
        Ok(ProjectedField {
            symbol: field,
            ty: projection.ty(),
            declaration: bytes(symbol.span()),
            member: bytes(*name_span),
        })
    }

    fn operand(
        &mut self,
        expr: ExpressionId,
        owner: usize,
    ) -> Result<(Option<usize>, Span), String> {
        let node = self.ast.expressions().get(expr).map_err(message)?;
        if matches!(node.payload(), Expression::Name) {
            self.require_root(expr)?;
            return Ok((None, bytes(node.span())));
        }
        let field = self.projected_field(expr)?;
        let ty = self.type_index(field.ty)?;
        let index = intern(
            &mut self.fields,
            field.symbol,
            Field {
                owner,
                ty,
                span: field.declaration,
            },
        );
        Ok((Some(index), field.member))
    }

    fn direct_call(
        &self,
        expr: ExpressionId,
        callee: ExpressionId,
    ) -> Result<(&'a UnitCallDescriptor, &'a UnitDeclaration), String> {
        let call = self
            .typed
            .call(UnitExpressionId::new(self.unit, expr))
            .ok_or("missing resolved call")?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return Err("requires a top-level source function".into());
        };
        if call.receiver().is_some()
            || !matches!(
                self.ast
                    .expressions()
                    .get(callee)
                    .map_err(message)?
                    .payload(),
                Expression::Name
            )
        {
            return Err("requires a direct call without a receiver".into());
        }
        let decl = self
            .names
            .index()
            .declarations()
            .get(target.index())
            .ok_or("missing selected declaration")?;
        Ok((call, decl))
    }

    // 同时返回声明的形参数，供解构入口核对所有形参都有显式实参。
    fn resolved_values(
        &self,
        expr: ExpressionId,
    ) -> Result<(usize, Vec<ResolvedValue<'a>>), String> {
        let mut values = Vec::new();
        let unit = self.unit;
        let node = self.ast.expressions().get(expr).map_err(message)?;
        let Expression::Call {
            callee, arguments, ..
        } = node.payload()
        else {
            return Err("requires a direct top-level call".into());
        };
        let (call, target) = self.direct_call(expr, *callee)?;
        if call.return_type() != self.unit_type {
            return Err("call must return Unit".into());
        }
        if arguments.is_empty() || arguments.len() != call.arguments().len() {
            return Err("requires explicitly supplied value arguments".into());
        }
        let signature = self
            .typed
            .signatures()
            .declaration(target.id())
            .and_then(|d| d.callable())
            .ok_or("missing selected parameter")?;
        // Phase 2 按源码顺序给出实参，再用所选形参的下标取声明和实例化类型。
        for argument in call.arguments() {
            if argument.mode() != ParameterMode::Value {
                return Err("selected parameter must be Own".into());
            }
            if argument.crosses_thread() {
                return Err("requires synchronous argument evaluation".into());
            }
            let parameter = signature
                .parameters()
                .get(argument.parameter_index())
                .ok_or("missing selected parameter")?;
            let symbol = parameter.symbol().ok_or("missing parameter symbol")?;
            let value = arguments
                .get(argument.argument_index())
                .ok_or("missing source argument")?
                .value;
            if self
                .typed
                .expression_type(UnitExpressionId::new(unit, value))
                != Some(argument.parameter_type())
            {
                return Err("operand and instantiated parameter must have the same type".into());
            }
            values.push(ResolvedValue {
                expression: value,
                ty: argument.parameter_type(),
                symbol,
                instance: call.instance(),
                parameter: bytes(parameter.span()),
            });
        }
        Ok((signature.parameters().len(), values))
    }

    fn append_call_uses(
        &mut self,
        expr: ExpressionId,
        owner: usize,
        uses: &mut Vec<ValueUse>,
    ) -> Result<(), String> {
        for value in self.resolved_values(expr)?.1 {
            let (field, span) = self.operand(value.expression, owner)?;
            let ty = self.type_index(value.ty)?;
            let parameter = intern(
                &mut self.parameters,
                (value.symbol, value.instance),
                ValueParameter {
                    ty,
                    mode: Mode::Own,
                    span: value.parameter,
                },
            );
            uses.push(ValueUse {
                field,
                parameter,
                span,
            });
        }
        Ok(())
    }
    fn open(
        ast: &'a SyntaxAst,
        names: &'a CompilationUnitNames,
        typed: &'a CompilationUnitTypes,
        selected_name: &str,
    ) -> Result<(Self, &'a [StatementId]), String> {
        let (mut replay, signature, statements) =
            Self::open_body(ast, names, typed, selected_name)?;
        replay.root = match signature.parameters() {
            [] => None,
            [param] if param.mode() == ParameterMode::Value => Some((
                param.symbol().ok_or("missing root parameter symbol")?,
                param.ty(),
            )),
            _ => return Err("requires no parameter or one Own root parameter".into()),
        };
        Ok((replay, statements))
    }

    fn open_body(
        ast: &'a SyntaxAst,
        names: &'a CompilationUnitNames,
        typed: &'a CompilationUnitTypes,
        selected_name: &str,
    ) -> Result<(Self, &'a UnitCallableSignature, &'a [StatementId]), String> {
        Self::open_decl(ast, names, typed, function(names, selected_name)?)
    }

    fn open_decl(
        ast: &'a SyntaxAst,
        names: &'a CompilationUnitNames,
        typed: &'a CompilationUnitTypes,
        decl: &UnitDeclaration,
    ) -> Result<(Self, &'a UnitCallableSignature, &'a [StatementId]), String> {
        let signature = typed
            .signatures()
            .declaration(decl.id())
            .and_then(|d| d.callable())
            .ok_or("missing function signature")?;
        let unit_type = typed
            .types()
            .builtin(BuiltinType::Unit)
            .ok_or("missing Unit type")?;
        if signature.return_type() != unit_type || !signature.type_parameters().is_empty() {
            return Err("requires a concrete Unit-returning function".into());
        }
        let replay = Replay {
            ast,
            names,
            typed,
            unit: decl.source_unit(),
            root: None,
            unit_type,
            types: vec![],
            fields: vec![],
            parameters: vec![],
        };
        Ok((replay, signature, body(ast, decl.root())?))
    }
}

pub(super) fn from_source(source: &str, selected_name: &str) -> Result<Input, String> {
    with_source(source, |ast, names, typed| {
        let (mut replay, statements) = Replay::open(ast, names, typed, selected_name)?;
        let (_, ty) = replay.root.ok_or("requires a single Own root parameter")?;
        if typed.copyability(ty) != Copyability::MoveOnly {
            return Err("requires a MoveOnly Own root parameter".into());
        }
        let owner = replay.type_index(ty)?;
        let mut uses = Vec::new();
        for &statement in statements {
            let expr = replay.statement_call(statement)?;
            replay.append_call_uses(expr, owner, &mut uses)?;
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
    })
}
