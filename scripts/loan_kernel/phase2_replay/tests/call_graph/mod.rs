//! 只在离线测试内构造带来源的求值图，生产投影与所有权检查均不作为输入。
mod project;
mod verify;

use crate::{host, output_host::Source};
use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor, analyze_unit_names},
    ast::{ExpressionId, ItemId},
    name_resolution::{SymbolKind, UnitDeclaration},
    ownership_checking::{CompilationUnitOwnership, check_compilation_unit_ownership},
    parser::{Expression, FunctionBody, FunctionForm, Item, LiteralKind, NameMarker, VariableKind},
    source::{SourceId, SourceMap, Span},
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CompilationUnitTypes, ParameterMode, TypeEnvironment,
        UnitCallArgumentDescriptor, UnitCallReceiverDescriptor, UnitCallTarget,
        UnitCallableSignature, UnitCallableTarget, UnitConstructionTarget,
        UnitElementPlaceDescriptor, UnitExpressionId, UnitStatementId, UnitTypeId,
        ValidatedCompilationUnitTypes, standard_environments,
    },
};
use lang_frontend_kernel::input::{BlockId, Edge};
use std::collections::BTreeMap;

pub(crate) struct Unit<'a> {
    pub(crate) snapshot: &'a UnitNameSnapshot,
    pub(crate) environment: &'a TypeEnvironment,
    pub(crate) validated: &'a ValidatedCompilationUnitTypes,
    facts: Source<'a>,
}

pub(crate) fn with_source<T>(
    source: &str,
    inspect: impl FnOnce(&Unit<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let mut sources = SourceMap::new();
    let user = sources
        .add_source("phase2-replay.ko", source)
        .map_err(host::message)?;
    let (names, types) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(user)],
        names,
    )
    .map_err(host::message)?;
    inspect_user(snapshot, &types, user, inspect)
}

pub(crate) fn with_standard_source<T>(
    source: &str,
    inspect: impl FnOnce(&Unit<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let standard = host::standard::standard_unit(source, "main.ko")?;
    inspect_user(standard.snapshot, &standard.types, standard.user, inspect)
}

// 两个入口都由宿主在原名称、源码和环境上定型，调用方不能另配 AST 或 types。
fn inspect_user<T>(
    snapshot: UnitNameSnapshot,
    environment: &TypeEnvironment,
    user: SourceId,
    inspect: impl FnOnce(&Unit<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let validated = host::checked_types(&snapshot, environment)?
        .validate()
        .map_err(|_| "B04: unsupported non-basic Phase 2 unit")?;
    let typed = validated.types();
    let names = snapshot.names();
    let unit = names
        .index()
        .source_units()
        .iter()
        .find(|s| s.source_id() == user)
        .ok_or("missing user unit")?
        .id();
    let ast = snapshot
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == user)
        .ok_or("missing user syntax")?
        .ast();
    inspect(&Unit {
        snapshot: &snapshot,
        environment,
        validated: &validated,
        facts: Source {
            ast,
            names,
            typed,
            unit,
        },
    })
}

pub(crate) struct Body<'a> {
    facts: &'a Source<'a>,
    declaration: &'a UnitDeclaration,
    signature: &'a UnitCallableSignature,
    body: FunctionBody,
    span: Span,
}

impl Unit<'_> {
    /// 参考图和预期轨迹建立完成后，再取同轮前端的判定与清理事实。
    pub(crate) fn observe(&self) -> Result<CompilationUnitOwnership, String> {
        check_compilation_unit_ownership(
            self.snapshot.sources(),
            &self.snapshot.inputs(),
            self.snapshot.validated_names().ok_or("invalid names")?,
            self.environment,
            self.validated,
        )
        .map_err(host::message)
    }

    pub(crate) fn function(&self, name: &str) -> Result<Body<'_>, String> {
        let f = &self.facts;
        let decl = host::function_in_source(f.names, f.ast.source_id(), name)?;
        let signature = f
            .typed
            .signatures()
            .declaration(decl.id())
            .and_then(|s| s.callable())
            .ok_or("missing function signature")?;
        self.body(decl, signature, decl.root())
    }

    pub(crate) fn method(&self, owner: &str, name: &str) -> Result<Body<'_>, String> {
        let f = &self.facts;
        let decl = f
            .names
            .index()
            .declarations()
            .iter()
            .find(|d| {
                d.source_unit() == f.unit && d.name() == owner && d.kind() == SymbolKind::Classifier
            })
            .ok_or("missing class declaration")?;
        let nominal = f
            .typed
            .signatures()
            .declaration(decl.id())
            .and_then(|s| s.nominal())
            .ok_or("missing class signature")?;
        let mut methods = nominal.members().iter().filter(|m| m.name() == name);
        let signature = methods.next().ok_or("missing method")?;
        if methods.next().is_some() {
            return Err("ambiguous method".into());
        }
        let Item::Classifier(class) = f.item(decl.root())? else {
            return Err("not a class".into());
        };
        for &item in &class.body.as_ref().ok_or("missing class body")?.members {
            if matches!(f.item(item)?, Item::Function {name: NameMarker::Present(span), ..}
                if *span == signature.name_span() && signature.target() == UnitCallableTarget::Symbol(f.symbol_at(*span, SymbolKind::Function)?))
            {
                return self.body(decl, signature, item);
            }
        }
        Err("missing selected method in classifier body".into())
    }

    fn body<'a>(
        &'a self,
        declaration: &'a UnitDeclaration,
        signature: &'a UnitCallableSignature,
        item: ItemId,
    ) -> Result<Body<'a>, String> {
        let f = &self.facts;
        let Item::Function {
            name: NameMarker::Present(name),
            form,
            ..
        } = f.item(item)?
        else {
            return Err("missing source function".into());
        };
        if signature.name_span() != *name {
            return Err("mismatched declaration".into());
        }
        let body = match *form {
            FunctionForm::Explicit { body, .. } => body,
            FunctionForm::ImplicitUnitBlock(id) => FunctionBody::Block(id),
            _ => return Err("absent function body".into()),
        };
        let span = match body {
            FunctionBody::Expression { expression, .. } => f.expression(expression)?.span(),
            FunctionBody::Block(id) => f.statement(id)?.span(),
            FunctionBody::Absent => return Err("absent function body".into()),
        };
        Ok(Body {
            facts: f,
            declaration,
            signature,
            body,
            span,
        })
    }
}

impl<'a> Body<'a> {
    pub(crate) fn span(&self) -> Span {
        self.span
    }
    pub(crate) fn facts(&self) -> &'a Source<'a> {
        self.facts
    }
    pub(crate) fn declaration(&self) -> &'a UnitDeclaration {
        self.declaration
    }
    pub(crate) fn signature(&self) -> &'a UnitCallableSignature {
        self.signature
    }

    pub(crate) fn block_id(&self) -> Result<UnitStatementId, String> {
        let FunctionBody::Block(id) = self.body else {
            return Err("missing block".into());
        };
        Ok(UnitStatementId::new(self.facts.unit, id))
    }

    pub(crate) fn project(&self) -> Result<Graph<'a>, String> {
        project::build(self)
    }

    fn contains(&self, span: Span) -> bool {
        span.source_id() == self.span.source_id()
            && self.span.start() <= span.start()
            && span.end() <= self.span.end()
    }

    // 隐式字段和 borrow val 也能解析成名称，不能把它们当成直接根。
    fn direct_name(&self, id: ExpressionId) -> bool {
        let f = self.facts;
        let Ok(symbol) = f.named_symbol(id) else {
            return false;
        };
        self.signature
            .parameters()
            .iter()
            .any(|p| p.symbol() == Some(symbol))
            || f.ast.items().iter().any(|(_, node)| {
                self.contains(node.span())
                    && matches!(node.payload(), Item::Variable {
                    name: NameMarker::Present(at), kind: VariableKind::Val | VariableKind::Var, ..
                } if f.symbol_at(*at, SymbolKind::Variable) == Ok(symbol))
            })
    }

    // 限定可对照的语法位置。普通调用、返回来源和写入都不凭下标的形状进入图。
    fn indexed_arguments(
        &self,
    ) -> Result<BTreeMap<UnitExpressionId, UnitElementPlaceDescriptor>, String> {
        let mut reads = BTreeMap::new();
        if self.signature.borrow_return().is_none() {
            return Ok(reads);
        }
        let f = self.facts;
        let mut returned = |value| -> Result<(), String> {
            let id = f.ungroup(value)?;
            let Expression::Call { arguments, .. } = f.expression(id)?.payload() else {
                return Ok(());
            };
            let Some(call) = f.typed.call(f.id(id)) else {
                return Ok(());
            };
            let Some(BorrowReturnOrigin::Parameter(source)) =
                call.borrow_return().map(|r| r.origin())
            else {
                return Ok(());
            };
            for (i, arg) in arguments.iter().enumerate() {
                let inner = f.ungroup(arg.value)?;
                let Expression::Index { receiver, index } = *f.expression(inner)?.payload() else {
                    continue;
                };
                let binding = call.arguments().get(i).ok_or("missing argument binding")?;
                let subscript = f.ungroup(index)?;
                let place = f
                    .typed
                    .element_place(f.id(inner))
                    .ok_or("B04: unsupported subscript")?;
                if !matches!(call.target(), UnitCallTarget::Declaration(_))
                    || call.receiver().is_some()
                    || arg.mode_marker.is_some()
                    || binding.argument_index() != i
                    || binding.parameter_index() == source
                    || binding.mode() != ParameterMode::Borrow
                    || binding.parameter_type() != place.element_type()
                    || f.typed.expression_type(f.id(arg.value)) != Some(binding.parameter_type())
                    || f.typed.expression_type(f.id(index)) != Some(f.builtin(BuiltinType::Int)?)
                    || !self.direct_name(f.ungroup(receiver)?)
                    || !(matches!(
                        f.expression(subscript)?.payload(),
                        Expression::Literal(LiteralKind::Integer(_))
                    ) || self.direct_name(subscript))
                {
                    return Err("B04: unsupported indexed argument".into());
                }
                reads.insert(f.id(inner), place);
            }
            Ok(())
        };
        if let FunctionBody::Expression { expression, .. } = self.body {
            returned(expression)?;
        }
        for (_, node) in f.ast.expressions().iter() {
            if let Expression::Return {
                value: Some(value), ..
            } = *node.payload()
                && self.contains(node.span())
            {
                returned(value)?;
            }
        }
        Ok(reads)
    }
}

impl Source<'_> {
    pub(super) fn ungroup(&self, mut id: ExpressionId) -> Result<ExpressionId, String> {
        while let Expression::Group { expression } = *self.expression(id)?.payload() {
            id = expression;
        }
        Ok(id)
    }
}

#[derive(Clone)]
pub(crate) struct Graph<'a> {
    typed: &'a CompilationUnitTypes,
    pub(crate) caller: UnitCallableTarget,
    pub(crate) span: Span,
    pub(crate) entry: BlockId,
    pub(crate) blocks: Vec<Block>,
}

#[derive(Clone, Debug)]
pub(crate) struct Block {
    pub(crate) steps: Vec<Step>,
    pub(crate) guard: Option<Guard>,
    pub(crate) edge: Edge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Guard {
    Truth(UnitExpressionId),
    NonNull(UnitExpressionId),
}

#[derive(Clone, Debug)]
pub(crate) struct Step {
    pub(crate) id: UnitExpressionId,
    pub(crate) span: Span,
    pub(crate) kind: Kind,
}

#[derive(Clone, Debug)]
pub(crate) enum Kind {
    Eval,
    Construct(UnitConstructionTarget),
    Call(Box<Call>),
    Null,
}

#[derive(Clone, Debug)]
pub(crate) struct Call {
    pub(crate) target: UnitCallTarget,
    // 外部函数没有源码声明，成员及跨文件扩展保留其声明名的完整 SourceId 和区间。
    pub(crate) target_span: Option<Span>,
    pub(crate) type_arguments: Vec<UnitTypeId>,
    pub(crate) receiver: Option<UnitCallReceiverDescriptor>,
    pub(crate) arguments: Vec<Argument>,
}

#[derive(Clone, Debug)]
pub(crate) struct Argument {
    pub(crate) id: UnitExpressionId,
    pub(crate) span: Span,
    pub(crate) selected: UnitCallArgumentDescriptor,
    pub(crate) element: Option<UnitElementPlaceDescriptor>,
}
