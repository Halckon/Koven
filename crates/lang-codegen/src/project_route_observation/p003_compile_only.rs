//! Test-only bridge for the two exact P0-03 poll reductions, not a general
//! lowering or execution API. It consumes the caller's checked Unit as-is.
use super::{
    FunctionIdentity, Phase, ProjectRoute, ProjectSourceRole, Scope, attempt, begin, capture_scope,
    identity,
};
use crate::ssa::{
    model::{FunctionId, Origin, Program},
    unit_lower::lower_owned_unit_with_entry,
    verify::verify_program_for_lowering,
};
use lang_frontend::{
    name_resolution::{DeclarationId, SourceUnitId, SymbolKind},
    ownership_checking::OwnedCompilationUnitView,
    parser::Item,
    source::{SourceId, Span},
    type_checking::{
        BuiltinType, IntrinsicTypeConstructor, ParameterMode, UnitCallableTarget, UnitItemId,
        UnitTypeId, UnitTypeKind,
    },
};

const NET: &str = include_str!("../../../lang-std/koven/net/net.ko");
const DIRECT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../bench/v1-repairs/book-probes/direct/reduced.ko"
));
const ALTERNATIVE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../bench/v1-repairs/book-probes/alternative/reduced.ko"
));

/// Evidence of one actual ordinary Refine function that passed SSA and LLVM
/// verification. No native entry wrapper, program, IR, object, or execution.
#[derive(Debug, PartialEq, Eq)]
pub struct PollCompileReceipt {
    /// Actual authored source identity in the checked Unit.
    pub source: SourceId,
    /// Actual Unit registry identity.
    pub source_unit: SourceUnitId,
    /// Actual declared poll identity.
    pub declaration: DeclarationId,
    /// Actual authored poll item.
    pub owner: UnitItemId,
    /// Actual verified SSA identity.
    pub function: FunctionIdentity,
    /// Actual authenticated, non-synthetic function origin.
    pub origin: Span,
}

struct Expected {
    source: SourceId,
    unit: SourceUnitId,
    declaration: DeclarationId,
    owner: UnitItemId,
    owner_span: Span,
}

fn net_type(view: &OwnedCompilationUnitView<'_, '_>, ty: UnitTypeId, name: &str) -> bool {
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = view.types().types().get(ty)
    else {
        return false;
    };
    let index = view.names().names().index();
    let Some(decl) = index.declarations().get(declaration.index()) else {
        return false;
    };
    decl.id() == *declaration
        && decl.name() == name
        && arguments.is_empty()
        && index
            .packages()
            .get(decl.package().index())
            .is_some_and(|package| {
                package.id() == decl.package()
                    && package
                        .name()
                        .is_some_and(|package| package.segments() == ["koven", "net"])
            })
        && index
            .source_units()
            .get(decl.source_unit().index())
            .is_some_and(|unit| {
                unit.id() == decl.source_unit()
                    && unit.source_id() == decl.name_span().source_id()
                    && view.sources().slice(decl.name_span()) == Ok(name)
                    && view.sources().source_text(unit.source_id()) == Ok(NET)
                    && view.inputs().iter().any(|input| {
                        input.source_id() == unit.source_id()
                            && input.parsed().source_id() == unit.source_id()
                            && input
                                .logical_path()
                                .is_some_and(|path| path == "koven/net/net.ko")
                    })
            })
}

fn expected(view: &OwnedCompilationUnitView<'_, '_>, user: SourceId) -> Option<Expected> {
    let raw = view.sources().source_text(user).ok()?;
    if !view.has_final_type_receipt()
        || !matches!((raw.len(), raw), (638, DIRECT) | (674, ALTERNATIVE))
        || !view.ownership().diagnostics().is_empty()
        || !view.ownership().deferred().is_empty()
    {
        return None;
    }
    let mut inputs = view
        .inputs()
        .iter()
        .filter(|input| input.source_id() == user);
    let input = inputs.next()?;
    if inputs.next().is_some() || input.parsed().source_id() != user {
        return None;
    }
    let names = view.names().names();
    let index = names.index();
    let mut declarations = index.declarations().iter().filter(|row| {
        row.kind() == SymbolKind::Function
            && row.name() == "poll"
            && row.name_span().source_id() == user
    });
    let decl = declarations.next()?;
    if declarations.next().is_some()
        || index.declarations().get(decl.id().index()) != Some(decl)
        || view.sources().slice(decl.name_span()) != Ok("poll")
    {
        return None;
    }
    let unit = decl.source_unit();
    let row = index.source_units().get(unit.index())?;
    if row.id() != unit || row.source_id() != user {
        return None;
    }
    let owner = input.parsed().ast().items().get(decl.root()).ok()?;
    let Item::Function {
        extension_receiver: None,
        type_parameters,
        ..
    } = owner.payload()
    else {
        return None;
    };
    let span = owner.span();
    if !type_parameters.is_empty()
        || span.source_id() != user
        || span.start() > decl.name_span().start()
        || span.end() < decl.name_span().end()
    {
        return None;
    }
    let symbol = names.declaration_symbol(decl.id())?;
    let local = names.source_units().get(unit.index())?;
    if symbol.source_unit() != unit
        || local.source_unit() != unit
        || local.resolution().source_id() != user
        || !local.resolution().symbols().iter().any(|row| {
            row.id() == symbol.symbol()
                && row.kind() == SymbolKind::Function
                && row.span() == decl.name_span()
        })
    {
        return None;
    }
    let typed = view.types();
    let sig = typed.signatures().declaration(decl.id())?.callable()?;
    if sig.target() != UnitCallableTarget::Declaration(decl.id())
        || sig.name_span() != decl.name_span()
        || !sig.has_body()
        || sig.receiver().is_some()
        || !sig.type_parameters().is_empty()
        || typed.types().get(sig.return_type()) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
    {
        return None;
    }
    let [listener, peers] = sig.parameters() else {
        return None;
    };
    if listener.mode() != ParameterMode::Borrow
        || !net_type(view, listener.ty(), "TcpListener")
        || peers.mode() != ParameterMode::Inout
    {
        return None;
    }
    let Some(UnitTypeKind::Intrinsic {
        constructor: IntrinsicTypeConstructor::MutableList,
        arguments,
    }) = typed.types().get(peers.ty())
    else {
        return None;
    };
    let [stream] = arguments.as_slice() else {
        return None;
    };
    if !net_type(view, *stream, "TcpStream") {
        return None;
    }
    Some(Expected {
        source: user,
        unit,
        declaration: decl.id(),
        owner: UnitItemId::new(unit, decl.root()),
        owner_span: span,
    })
}

fn authenticated_poll(
    scope: &Scope,
    expected: &Expected,
    program: &Program,
    id: FunctionId,
) -> Option<PollCompileReceipt> {
    if scope.invalid
        || scope.phase != Phase::Started
        || scope.object.is_some()
        || scope.staged.is_some()
        || scope.published.is_some()
    {
        return None;
    }
    let (decl, sources) = scope.source_registry.as_ref()?;
    if *decl != expected.declaration
        || sources
            .iter()
            .filter(|row| row.source_id == expected.source && row.source_unit == expected.unit)
            .count()
            != 1
    {
        return None;
    }
    let mut candidates = scope
        .planned
        .iter()
        .filter(|(_, row)| row.callable == UnitCallableTarget::Declaration(expected.declaration));
    let (planned_id, row) = candidates.next()?;
    if candidates.next().is_some()
        || *planned_id != id
        || row.source_unit != expected.unit
        || row.owner_root != expected.owner
        || row.source_item != expected.owner
        || row.owner_span != expected.owner_span
        || row.role != ProjectSourceRole::Ordinary
        || row.lambda.is_some()
        || !row.type_arguments.is_empty()
        || row.static_self.is_some()
        || !row.callable_arguments.is_empty()
        || row.lowering_span.source_id() != expected.source
        || row.lowering_span.start() < expected.owner_span.start()
        || row.lowering_span.end() > expected.owner_span.end()
    {
        return None;
    }
    let event = scope.completed.get(&id)?;
    let mut functions = program
        .modules
        .iter()
        .flat_map(|module| module.functions.iter())
        .filter(|f| f.id() == id);
    let function = functions.next()?;
    if functions.next().is_some()
        || function.origin != Origin::Source(row.lowering_span)
        || event.origin != function.origin
        || event.name != function.name
        || event.route != ProjectRoute::Refine
        || event
            .role
            .is_some_and(|role| role != ProjectSourceRole::Ordinary)
    {
        return None;
    }
    Some(PollCompileReceipt {
        source: expected.source,
        source_unit: expected.unit,
        declaration: expected.declaration,
        owner: expected.owner,
        function: identity(id),
        origin: row.lowering_span,
    })
}

/// Compile only one authenticated original poll (638/674 exact bytes) using
/// the caller's existing final-type, name and ownership products. Reject
/// any other source or route. Never run or publish native artifacts.
pub fn verify_original_poll(
    view: &OwnedCompilationUnitView<'_, '_>,
    user_source: SourceId,
) -> Result<PollCompileReceipt, String> {
    let expected = expected(view, user_source).ok_or("P003 source/signature admission")?;
    let (lowered, scope) = capture_scope(None, || {
        attempt();
        begin(
            view.sources(),
            view.inputs(),
            view.names(),
            expected.declaration,
        );
        lower_owned_unit_with_entry(view, expected.declaration)
    });
    let (program, id) = lowered.map_err(|error| format!("P003 ordinary lowering: {error:?}"))?;
    verify_program_for_lowering(&program)
        .map_err(|error| format!("P003 SSA verification: {error:?}"))?;
    let receipt = authenticated_poll(&scope, &expected, &program, id).ok_or_else(|| {
        format!(
            "P003 actual ordinary Refine route: identity={:?}, actual={:?}, invalid_scope={}",
            identity(id),
            scope.completed.get(&id).map(|event| event.route),
            scope.invalid,
        )
    })?;
    crate::llvm::verify_without_native_entry(&program)
        .map_err(|error| format!("P003 LLVM verification: {error:?}"))?;
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_route_observation::{self as observation, SourceEvidence, SourceReceipt};
    use lang_frontend::{
        lexer::lex,
        name_resolution::{SourceUnitInput, index_compilation_unit},
        parser::parse_file,
        source::SourceMap,
    };

    #[test]
    fn p003_compile_only_rejects_forged_and_ambiguous_route_events() {
        // Synthetic receipt-matcher controls only; the actual four host cases
        // below the CLI entry are the only evidence of the real poll product.
        let mut sources = SourceMap::new();
        let raw = "fun poll(): Unit {}";
        let source = sources.add_source("poll.ko", raw).unwrap();
        let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        let inputs = [SourceUnitInput::memory_document(source, &parsed)];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let decl = index
            .declarations()
            .iter()
            .find(|r| r.name() == "poll")
            .unwrap();
        let owner_span = parsed.ast().items().get(decl.root()).unwrap().span();
        let expected = Expected {
            source,
            unit: decl.source_unit(),
            declaration: decl.id(),
            owner: UnitItemId::new(decl.source_unit(), decl.root()),
            owner_span,
        };
        let mut foreign_sources = SourceMap::new();
        let foreign_source = foreign_sources.add_source("poll.ko", raw).unwrap();
        let foreign_span = foreign_sources
            .span(foreign_source, owner_span.start(), owner_span.end())
            .unwrap();
        let mut program = Program::default();
        let module = program.add_module("route-control");
        let module = program.module_mut(module).unwrap();
        let poll = module
            .add_function("descriptive", vec![], Origin::Source(owner_span))
            .unwrap();
        let other = module
            .add_function("other", vec![], Origin::Source(owner_span))
            .unwrap();
        let f = module.function(poll).unwrap();
        let planned = SourceEvidence {
            source_unit: expected.unit,
            source_item: expected.owner,
            owner_root: expected.owner,
            owner_span,
            source_token: 0,
            callable: UnitCallableTarget::Declaration(expected.declaration),
            type_arguments: vec![],
            static_self: None,
            callable_arguments: vec![],
            lowering_span: owner_span,
            lambda: None,
            role: ProjectSourceRole::Ordinary,
        };
        let (_, scope) = capture_scope(None, || {
            observation::with_scope(|scope| {
                scope.phase = Phase::Started;
                scope.source_registry = Some((
                    expected.declaration,
                    vec![SourceReceipt {
                        source_id: source,
                        source_unit: expected.unit,
                        root_identity: None,
                        logical_path: None,
                        text: raw.to_owned(),
                    }],
                ));
            });
            observation::planned(poll, planned.clone());
            observation::completed(f, ProjectRoute::Refine, None);
        });
        let mut scope = scope;
        assert!(authenticated_poll(&scope, &expected, &program, poll).is_some());
        assert!(authenticated_poll(&scope, &expected, &program, other).is_none());
        for route in [
            ProjectRoute::Compatibility,
            ProjectRoute::LegacyNoRefineEntry,
            ProjectRoute::Unclassified,
        ] {
            scope.completed.get_mut(&poll).unwrap().route = route;
            assert!(authenticated_poll(&scope, &expected, &program, poll).is_none());
        }
        scope.completed.get_mut(&poll).unwrap().route = ProjectRoute::Refine;
        scope.completed.get_mut(&poll).unwrap().origin = Origin::Source(foreign_span);
        assert!(authenticated_poll(&scope, &expected, &program, poll).is_none());
        scope.completed.get_mut(&poll).unwrap().origin = Origin::Source(owner_span);
        let event = scope.completed.remove(&poll).unwrap();
        assert!(authenticated_poll(&scope, &expected, &program, poll).is_none());
        scope.completed.insert(poll, event);
        scope.planned.insert(other, planned);
        assert!(authenticated_poll(&scope, &expected, &program, poll).is_none());
        scope.planned.remove(&other);
        scope.invalid = true;
        assert!(authenticated_poll(&scope, &expected, &program, poll).is_none());
        assert!(!observation::active());
    }

    #[test]
    fn p003_compile_only_scope_rejects_nested_attempts_and_unwinds() {
        let (_, scope) = capture_scope(None, || {
            let caught = std::panic::catch_unwind(|| capture_scope(None, || ()));
            assert!(caught.is_err());
            assert!(!observation::active());
        });
        assert!(scope.invalid && scope.object.is_none());
        assert!(!observation::active());
        let caught = std::panic::catch_unwind(|| capture_scope(None, || panic!("unwind")));
        assert!(caught.is_err());
        assert!(!observation::active());
        let (_, scope) = capture_scope(None, || {
            attempt();
            attempt();
        });
        assert!(scope.invalid && scope.object.is_none());
        assert!(!observation::active());
    }
}
