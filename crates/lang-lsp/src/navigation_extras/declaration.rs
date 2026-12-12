//! `textDocument/declaration` 实现：对 `override` 方法声明及调用点直达接口声明，其余符号解析至其声明位置（SPEC-0392 §856）。

use lang_frontend::{
    name_resolution::{Namespace, SourceUnitId},
    type_checking::{NominalKind, UnitTypeKind},
};
use lsp_types::{GotoDefinitionResponse, Location, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 计算光标处符号的声明目标（对重写接口方法的声明与调用点优先跳转到对应接口方法声明）。
pub(crate) fn declaration<F>(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    offset: usize,
    uri_for_unit: F,
) -> Result<Option<GotoDefinitionResponse>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let Some((_, targets)) = snapshot.definitions().entry_at(source_unit, offset) else {
        return Ok(None);
    };
    if targets.is_empty() {
        return Ok(None);
    }

    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();

    if let Some(typed) = snapshot.typed() {
        let mut iface_locations = Vec::new();
        for target in targets {
            for decl in names.index().declarations() {
                if decl.namespace() != Namespace::Type {
                    continue;
                }
                let Some(nominal) = typed
                    .signatures()
                    .declaration(decl.id())
                    .and_then(|s| s.nominal())
                else {
                    continue;
                };
                if nominal.kind() == NominalKind::Interface {
                    continue;
                }
                let Some(member) = nominal
                    .members()
                    .iter()
                    .find(|m| m.name_span() == target.span)
                else {
                    continue;
                };
                let member_key =
                    crate::signature_help::callable_signature_key(member, typed, names, &[]);
                for &iface_ty in nominal.interfaces() {
                    let Some(UnitTypeKind::Nominal {
                        declaration: iface_id,
                        arguments,
                    }) = typed.types().get(iface_ty)
                    else {
                        continue;
                    };
                    let Some(iface_decl) = names
                        .index()
                        .declarations()
                        .iter()
                        .find(|d| d.id() == *iface_id)
                    else {
                        continue;
                    };
                    let Some(iface_nominal) = typed
                        .signatures()
                        .declaration(*iface_id)
                        .and_then(|s| s.nominal())
                    else {
                        continue;
                    };
                    let iface_subst = [crate::ide_features::nominal_type_substitutions(
                        iface_nominal,
                        arguments,
                    )];
                    for iface_member in iface_nominal.members() {
                        if iface_member.name() == member.name()
                            && crate::signature_help::callable_signature_key(
                                iface_member,
                                typed,
                                names,
                                &iface_subst,
                            ) == member_key
                            && let Some(uri) = uri_for_unit(iface_decl.source_unit())
                        {
                            let range = span_range(sources, iface_member.name_span())?;
                            iface_locations.push(Location::new(uri, range));
                        }
                    }
                }
            }
        }
        if !iface_locations.is_empty() {
            return Ok(finish_locations(iface_locations));
        }
    }

    let mut locations = Vec::with_capacity(targets.len());
    for target in targets {
        if let Some(uri) = uri_for_unit(target.source_unit) {
            let range = span_range(sources, target.span)?;
            locations.push(Location::new(uri, range));
        }
    }
    Ok(finish_locations(locations))
}

fn finish_locations(mut locations: Vec<Location>) -> Option<GotoDefinitionResponse> {
    locations.sort_by(|a, b| {
        (
            a.uri.as_str(),
            a.range.start.line,
            a.range.start.character,
            a.range.end.line,
            a.range.end.character,
        )
            .cmp(&(
                b.uri.as_str(),
                b.range.start.line,
                b.range.start.character,
                b.range.end.line,
                b.range.end.character,
            ))
    });
    locations.dedup();
    match locations.len() {
        0 => None,
        1 => Some(GotoDefinitionResponse::Scalar(
            locations.into_iter().next()?,
        )),
        _ => Some(GotoDefinitionResponse::Array(locations)),
    }
}
