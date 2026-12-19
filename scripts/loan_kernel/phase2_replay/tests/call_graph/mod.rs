//! 只在离线测试内构造带来源的求值图，生产投影与所有权检查均不作为输入。
mod project;
mod verify;

use crate::{host, output_host::Source};
use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor, analyze_unit_names},
    ast::ItemId,
    name_resolution::{SymbolKind, UnitDeclaration},
    ownership_checking::{CompilationUnitOwnership, check_compilation_unit_ownership},
    parser::{FunctionBody, FunctionForm, Item, NameMarker},
    source::{SourceId, SourceMap, Span},
    type_checking::{
        CompilationUnitTypes, TypeEnvironment, UnitCallArgumentDescriptor,
        UnitCallReceiverDescriptor, UnitCallTarget, UnitCallableSignature, UnitCallableTarget,
        UnitConstructionTarget, UnitExpressionId, UnitTypeId, ValidatedCompilationUnitTypes,
        standard_environments,
    },
};
use lang_frontend_kernel::input::{BlockId, Edge};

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

    pub(crate) fn project(&self) -> Result<Graph<'a>, String> {
        project::build(self)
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
}
