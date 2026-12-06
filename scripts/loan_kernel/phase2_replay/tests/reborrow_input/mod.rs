//! 将所选函数唯一一次直接调用的一级字段借用，投影为离线内核的输入。
use crate::host::{bytes, function, message, type_class, with_source};
use koven_offline_kernel::{
    field_reborrow::{Argument, FieldDecl, Input, Root},
    field_values::{Field, ValueParameter},
    input::{Mode, Span},
};
use lang_frontend::{
    ast::{ItemId, StatementId},
    name_resolution::{
        CompilationUnitNames, SourceUnitId, Symbol, SymbolKind, UnitDeclaration,
        UnitReferenceTarget, UnitSymbolId,
    },
    parser::{
        CallArgument, Expression, FunctionBody, FunctionForm, Item, NameMarker,
        ParameterModeMarker, Statement, StringPart, SyntaxAst, VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, CompilationUnitTypes, ExpressionCategory, NominalKind,
        ParameterMode, UnitAggregateProjectionReceiver, UnitCallTarget, UnitCallableSignature,
        UnitConstructionTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

fn mode(value: ParameterMode) -> Result<Mode, String> {
    match value {
        ParameterMode::Borrow => Ok(Mode::Shared),
        ParameterMode::Inout => Ok(Mode::Inout),
        ParameterMode::Value => Err("requires a borrow or inout parameter".into()),
    }
}

fn intern<K: PartialEq, V>(rows: &mut Vec<(K, V)>, key: K, value: V) -> usize {
    rows.iter()
        .position(|(found, _)| *found == key)
        .unwrap_or_else(|| {
            rows.push((key, value));
            rows.len() - 1
        })
}

struct Snapshot<'a> {
    ast: &'a SyntaxAst,
    names: &'a CompilationUnitNames,
    typed: &'a CompilationUnitTypes,
    unit: SourceUnitId,
    unit_type: UnitTypeId,
}

impl<'a> Snapshot<'a> {
    fn item(&self, mut id: ItemId) -> Result<&'a Item, String> {
        loop {
            match self.ast.items().get(id).map_err(message)?.payload() {
                Item::Modified { declaration, .. } => id = *declaration,
                item => return Ok(item),
            }
        }
    }

    fn statement(&self, id: StatementId) -> Result<&'a Statement, String> {
        Ok(self.ast.statements().get(id).map_err(message)?.payload())
    }

    fn symbol(&self, id: UnitSymbolId, kind: SymbolKind) -> Result<&'a Symbol, String> {
        self.names
            .source_units()
            .get(self.unit.index())
            .and_then(|u| u.resolution().symbols().get(id.symbol().index()))
            .filter(|s| id.source_unit() == self.unit && s.kind() == kind && !s.is_synthetic())
            .ok_or_else(|| "missing source declaration for symbol".into())
    }

    fn callable(&self, decl: &UnitDeclaration) -> Result<&'a UnitCallableSignature, String> {
        self.typed
            .signatures()
            .declaration(decl.id())
            .and_then(|d| d.callable())
            .filter(|s| {
                decl.source_unit() == self.unit
                    && decl.kind() == SymbolKind::Function
                    && s.type_parameters().is_empty()
                    && s.receiver().is_none()
                    && s.result_source() == CallableResultSource::Owned
                    && s.return_type() == self.unit_type
            })
            .ok_or_else(|| "requires a concrete ordinary Unit-returning function".into())
    }

    fn statements(&self, caller: &UnitDeclaration) -> Result<&'a [StatementId], String> {
        let Item::Function {
            form:
                FunctionForm::ImplicitUnitBlock(block)
                | FunctionForm::Explicit {
                    body: FunctionBody::Block(block),
                    ..
                },
            extension_receiver: None,
            ..
        } = self.item(caller.root())?
        else {
            return Err("caller must have a block body".into());
        };
        match self.statement(*block)? {
            Statement::Block { elements } => Ok(elements.as_slice()),
            _ => Err("caller must have a block body".into()),
        }
    }

    fn local_owner(
        &self,
        statement: StatementId,
    ) -> Result<(UnitSymbolId, UnitTypeId, Root), String> {
        let Statement::LocalVariable { declaration } = self.statement(statement)? else {
            return Err("requires a local initializer before the call".into());
        };
        let Item::Variable {
            kind: VariableKind::Val | VariableKind::Var,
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
            return Err("requires a named val or var".into());
        };
        let unit = &self.names.source_units()[self.unit.index()];
        let symbol = unit
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.span() == *name && s.kind() == SymbolKind::Variable && !s.is_synthetic())
            .ok_or("missing local variable symbol")?;
        let root = UnitSymbolId::new(self.unit, symbol.id());
        let owner = self
            .typed
            .symbol_type(root)
            .ok_or("missing local variable type")?;
        let constructor = self
            .typed
            .construction(UnitExpressionId::new(self.unit, *initializer))
            .ok_or("local must be initialized by a direct class construction")?;
        let Some(UnitTypeKind::Nominal { declaration, .. }) = self.typed.types().get(owner) else {
            return Err("local must have an ordinary class type".into());
        };
        if constructor.target() != UnitConstructionTarget::Nominal(*declaration)
            || constructor.result_type() != owner
            || !constructor.arguments().iter().all(|a| {
                self.ast
                    .expressions()
                    .get(a.argument().expression())
                    .is_ok_and(|e| match e.payload() {
                        Expression::Literal(_) => true,
                        Expression::String { parts } => {
                            parts.iter().all(|p| matches!(p, StringPart::Text(_)))
                        }
                        _ => false,
                    })
            })
        {
            return Err("requires an exact class construction with literal arguments".into());
        }
        Ok((
            root,
            owner,
            Root::LocalOwner {
                ty: 0,
                span: bytes(*name),
            },
        ))
    }

    /// 主构造器的 AST 保存 val/var。用同一 owner 和声明名称区间与真实字段符号相连。
    fn field_decl(
        &self,
        owner: UnitTypeId,
        id: UnitSymbolId,
        ty: usize,
    ) -> Result<FieldDecl, String> {
        let Some(UnitTypeKind::Nominal { declaration, .. }) = self.typed.types().get(owner) else {
            return Err("parent must have a source class type".into());
        };
        let field = self
            .typed
            .signatures()
            .declaration(*declaration)
            .and_then(|d| d.nominal())
            .filter(|n| n.kind() == NominalKind::Class)
            .and_then(|n| n.fields().iter().find(|f| f.symbol() == id))
            .ok_or("projected field must belong to the ordinary parent class")?;
        let decl = &self.names.index().declarations()[declaration.index()];
        let Item::Classifier(classifier) = self.item(decl.root())? else {
            return Err("missing class declaration".into());
        };
        let symbol = self.symbol(id, SymbolKind::Field)?;
        let syntax = classifier
            .primary_constructor
            .as_ref()
            .and_then(|constructor| {
                constructor
                    .fields
                    .iter()
                    .find(|f| f.name == NameMarker::Present(field.span()))
            })
            .filter(|_| field.span() == symbol.span())
            .ok_or("missing constructor field declaration")?;
        let mutable = match syntax.kind {
            VariableKind::Var => true,
            VariableKind::Val => false,
            _ => return Err("requires a val or var field".into()),
        };
        Ok(FieldDecl {
            field: Field {
                owner: 0,
                ty,
                span: bytes(symbol.span()),
            },
            mutable,
        })
    }

    fn argument(
        &self,
        actual: &CallArgument,
        root: UnitSymbolId,
        expected: UnitTypeId,
    ) -> Result<(UnitSymbolId, Span, Option<Span>), String> {
        let member = self.ast.expressions().get(actual.value).map_err(message)?;
        let Expression::Member {
            receiver,
            safe: false,
            ..
        } = member.payload()
        else {
            return Err("requires a direct ordinary field projection".into());
        };
        let base = self.ast.expressions().get(*receiver).map_err(message)?;
        if !matches!(base.payload(), Expression::Name)
            || !matches!(self.names.references_at(self.unit, base.span()), [r] if r.target() == &UnitReferenceTarget::Symbol(root))
        {
            return Err("field receiver must be the selected parent".into());
        }
        let receiver = UnitAggregateProjectionReceiver::Expression(UnitExpressionId::new(
            self.unit, *receiver,
        ));
        let projection = self
            .typed
            .aggregate_projection(UnitExpressionId::new(self.unit, actual.value))
            .filter(|p| p.receiver() == receiver && p.ty() == expected)
            .ok_or("missing typed field projection for this argument")?;
        let ampersand = match actual.mode_marker {
            None => None,
            Some(ParameterModeMarker::Inout(span)) => Some(bytes(span)),
            _ => return Err("unexpected actual mode marker".into()),
        };
        Ok((projection.field(), bytes(member.span()), ampersand))
    }
}

pub(super) fn from_source(source: &str, caller: &str) -> Result<(Input, [usize; 2]), String> {
    from_source_with_arity(source, caller)
}

fn project_array<T, const N: usize>(
    project: impl FnMut(usize) -> Result<T, String>,
) -> Result<[T; N], String> {
    (0..N)
        .map(project)
        .collect::<Result<Vec<_>, _>>()?
        .try_into()
        .map_err(|_| "unexpected projected argument count".into())
}

/// N 由本次离线查询指定。所有源码实参和所选形参都必须参与投影。
pub(super) fn from_source_with_arity<const N: usize>(
    source: &str,
    caller: &str,
) -> Result<(Input<N>, [usize; N]), String> {
    with_source(source, |ast, names, typed| {
        let caller = function(names, caller)?;
        let unit = caller.source_unit();
        let snap = Snapshot {
            ast,
            names,
            typed,
            unit,
            unit_type: typed
                .types()
                .builtin(BuiltinType::Unit)
                .ok_or("missing Unit")?,
        };
        let (root, owner, input_root, statement) = match (
            snap.callable(caller)?.parameters(),
            snap.statements(caller)?,
        ) {
            ([parent], [statement]) => {
                let root = parent.symbol().ok_or("missing parent symbol")?;
                let name = snap.symbol(root, SymbolKind::ValueParameter)?.span();
                (
                    root,
                    parent.ty(),
                    Root::ParentLoan(ValueParameter {
                        mode: mode(parent.mode())?,
                        ty: 0,
                        span: bytes(name),
                    }),
                    *statement,
                )
            }
            ([], [initializer, statement]) => {
                let (root, owner, input_root) = snap.local_owner(*initializer)?;
                (root, owner, input_root, *statement)
            }
            _ => {
                return Err(
                    "requires one parent call or a local initialization followed by one call"
                        .into(),
                );
            }
        };
        let mut types = vec![(owner, type_class(typed, owner)?)];
        let mut fields = Vec::new();
        let Statement::Expression { expression } = snap.statement(statement)? else {
            return Err("requires a call statement".into());
        };
        let expr = *expression;
        let Expression::Call {
            callee,
            arguments,
            type_arguments_span: None,
            ..
        } = ast.expressions().get(expr).map_err(message)?.payload()
        else {
            return Err("requires a direct call".into());
        };
        let call = typed
            .call(UnitExpressionId::new(unit, expr))
            .ok_or("missing selected call")?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return Err("requires a top-level source callee".into());
        };
        if call.receiver().is_some()
            || !matches!(
                ast.expressions().get(*callee).map_err(message)?.payload(),
                Expression::Name
            )
        {
            return Err("requires a direct top-level call".into());
        }
        let parameters = snap
            .callable(&names.index().declarations()[target.index()])?
            .parameters();
        if N == 0 || parameters.len() != N || arguments.len() != N || call.arguments().len() != N {
            // 保留双实参矩阵命令对范围外输入的原有 stderr。
            if N == 2 {
                return Err("requires two source arguments and two selected parameters".into());
            }
            return Err(format!(
                "requires {N} source arguments and {N} selected parameters in a nonempty call"
            ));
        }
        let formals = project_array(|i| {
            let formal = &parameters[i];
            snap.symbol(
                formal.symbol().ok_or("missing selected parameter")?,
                SymbolKind::ValueParameter,
            )?;
            Ok(ValueParameter {
                mode: mode(formal.mode())?,
                ty: intern(&mut types, formal.ty(), type_class(typed, formal.ty())?),
                span: bytes(formal.span()),
            })
        })?;
        let bound = project_array(|i| {
            let actual = &arguments[i];
            let binding = &call.arguments()[i];
            let selected = binding.parameter_index();
            let formal = parameters
                .get(selected)
                .ok_or("unknown selected parameter")?;
            if binding.argument_index() != i
                || binding.category() != ExpressionCategory::Place
                || binding.crosses_thread()
                || binding.mode() != formal.mode()
                || binding.parameter_type() != formal.ty()
            {
                return Err("field place differs from its resolved parameter binding".into());
            }
            let (id, place, ampersand) = snap.argument(actual, root, formal.ty())?;
            let field = intern(
                &mut fields,
                id,
                snap.field_decl(owner, id, formals[selected].ty)?,
            );
            Ok((
                Argument {
                    field,
                    place,
                    ampersand,
                },
                selected,
            ))
        })?;
        Ok((
            Input {
                source_len: source.len(),
                types: types.into_iter().map(|(_, class)| class).collect(),
                root: input_root,
                fields: fields.into_iter().map(|(_, field)| field).collect(),
                parameters: formals,
                arguments: bound.map(|(arg, _)| arg),
            },
            bound.map(|(_, index)| index),
        ))
    })
}

/// 批量重放显式区分本地根与父借用，两种模式各自选择约定的入口函数。
pub(super) fn matrix_input(source: &str, local: bool) -> Result<(Input, [usize; 2]), String> {
    let caller = if local { "main" } else { "relay" };
    let (input, bindings) = from_source(source, caller)?;
    if matches!(input.root, Root::LocalOwner { .. }) != local {
        return Err("selected caller has a different field root kind".into());
    }
    Ok((input, bindings))
}
