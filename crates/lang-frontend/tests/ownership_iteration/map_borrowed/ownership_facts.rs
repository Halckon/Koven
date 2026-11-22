//! Unit ownership diagnostics, binding identity, and effective cleanup.
//! The downstream grouped Map SSA gate checks live owner flow through the real CFG.
use super::{
    Report,
    cases::{Case, Expected, SourceKind},
    fixture::{Fixture, Sites, diagnostics},
    type_facts::{symbol_at, unit_reference, unit_symbol},
};
use lang_frontend::{
    diagnostic::Diagnostic,
    name_resolution::ValidatedCompilationUnitNames,
    ownership_checking::{
        CompilationUnitOwnership, OwnershipBindingKind, UnitDropPoint, UnitDropTarget,
    },
    type_checking::{CompilationUnitTypes, UnitExpressionId, UnitStatementId},
};

fn diagnostic_target(case: &Case, items: &[Diagnostic]) -> bool {
    match case.expected {
        Expected::Accepted(_) => items.is_empty(),
        Expected::Rejected(code) => items.len() == 1 && items[0].code().to_string() == code,
    }
}

pub(super) fn unit(
    case: &Case,
    fixture: &Fixture,
    sites: &Sites,
    names: &ValidatedCompilationUnitNames,
    raw: &CompilationUnitTypes,
    owned: &CompilationUnitOwnership,
    report: &mut Report,
) {
    report.record(
        "ownership diagnostic target",
        diagnostic_target(case, owned.diagnostics()),
        diagnostics(&fixture.sources, "ownership", owned.diagnostics()),
    );
    report.record(
        "ownership deferred",
        owned.deferred().is_empty(),
        owned.deferred(),
    );
    report.note("original ownership drops", owned.drops());
    report.note("formed owned locals", owned.formed_owned_locals());
    let Expected::Accepted(source_kind) = case.expected else {
        return;
    };
    let [source_names] = names.names().source_units() else {
        report.record(
            "unit source identity",
            false,
            names.names().source_units().len(),
        );
        return;
    };
    let unit = source_names.source_unit();
    let local_names = source_names.resolution();
    for span in sites.bindings {
        let symbol =
            symbol_at(local_names, span).and_then(|symbol| unit_symbol(raw, unit, symbol.id()));
        report.record(
            "component not formed owner",
            symbol.is_some_and(|symbol| !owned.formed_owned_locals().contains(&symbol)),
            symbol,
        );
        report.record(
            "component no named drop",
            symbol.is_some_and(|symbol| {
                owned
                    .drops()
                    .iter()
                    .all(|fact| fact.target() != UnitDropTarget::Named(symbol))
            }),
            symbol,
        );
        report.note(
            "component global binding kind (not Shared oracle)",
            symbol.map(|symbol| owned.binding_kind(symbol)),
        );
    }
    if let Some((span, initializer)) = sites.local {
        let local =
            symbol_at(local_names, span).and_then(|symbol| unit_symbol(raw, unit, symbol.id()));
        let drops = owned
            .drops()
            .iter()
            .filter(|fact| {
                local.is_some_and(|symbol| fact.target() == UnitDropTarget::Named(symbol))
            })
            .collect::<Vec<_>>();
        // UnitDropFact 没有 owner() API；真实 Named 身份与建立来源才是现有可查询合同。
        let valid = local.is_some_and(|symbol| owned.formed_owned_locals().contains(&symbol))
            && !drops.is_empty()
            && drops.iter().all(|fact| fact.value_origin() == span);
        report.record(
            "body local unit identity/origin cleanup",
            valid,
            (local, initializer, drops),
        );
    }
    let source_expression = UnitExpressionId::new(unit, sites.source);
    match source_kind {
        SourceKind::Owned | SourceKind::Borrowed => {
            let source = unit_reference(names, sites.source_span);
            let origin = source
                .and_then(|source| {
                    local_names.symbols().iter().find(|symbol| {
                        source.source_unit() == unit && symbol.id() == source.symbol()
                    })
                })
                .map(|symbol| symbol.span());
            let drops = owned
                .drops()
                .iter()
                .filter(|fact| {
                    source.is_some_and(|symbol| fact.target() == UnitDropTarget::Named(symbol))
                })
                .collect::<Vec<_>>();
            let kind = source.and_then(|source| owned.binding_kind(source));
            match source_kind {
                SourceKind::Owned => {
                    let valid = kind == Some(OwnershipBindingKind::Owned)
                        && !drops.is_empty()
                        && drops.iter().all(|fact| Some(fact.value_origin()) == origin);
                    report.record(
                        "owned named unit source final cleanup",
                        valid,
                        (source, kind, origin, drops),
                    );
                }
                SourceKind::Borrowed => {
                    let valid = kind == Some(OwnershipBindingKind::Shared)
                        && drops.is_empty()
                        && owned.drops().iter().all(|fact| {
                            fact.target() != UnitDropTarget::Temporary(source_expression)
                        });
                    report.record(
                        "borrowed unit source retained through continue",
                        valid,
                        (source, kind, drops, sites.transfer),
                    );
                }
                SourceKind::Temporary => unreachable!(),
            }
        }
        SourceKind::Temporary => {
            let drops = owned
                .drops()
                .iter()
                .filter(|fact| fact.target() == UnitDropTarget::Temporary(source_expression))
                .collect::<Vec<_>>();
            let statement = UnitStatementId::new(unit, sites.statement);
            let exhaustion = drops
                .iter()
                .filter(|fact| fact.point() == UnitDropPoint::LoopExit(statement))
                .count();
            let terminal = drops
                .iter()
                .filter(|fact| {
                    sites.transfer.is_some_and(|transfer| {
                        fact.point()
                            == UnitDropPoint::ControlTransfer(UnitExpressionId::new(unit, transfer))
                    })
                })
                .count();
            report.record(
                "temporary unit source exhaustion/terminal cleanup",
                drops.len() == 2
                    && exhaustion == 1
                    && terminal == 1
                    && drops
                        .iter()
                        .all(|fact| fact.value_origin() == sites.source_span),
                (source_expression, exhaustion, terminal, drops),
            );
        }
    }
}
