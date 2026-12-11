//! 泛型成员方法调用的接收者类型替换悬停格式化（独立拆分以保持 `ide_features.rs` 精简）。

use lang_frontend::{
    name_resolution::CompilationUnitNames,
    source::Span,
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, CompilationUnitTypes, ParameterMode, UnitTypeId,
        UnitTypeKind, UnitTypeParameterBound,
    },
};

use super::{format_unit_type_with_substitutions, nominal_type_substitutions};

pub(super) fn format_substituted_member_hover(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    target_span: Span,
    mut recv_ty: UnitTypeId,
    raw_header: &str,
) -> Option<String> {
    let mut resolved_recv = None;
    for _ in 0..8 {
        match typed.types().get(recv_ty)? {
            UnitTypeKind::Nullable(inner)
            | UnitTypeKind::EnumCase { root: inner, .. }
            | UnitTypeKind::StaticSelf(inner) => recv_ty = *inner,
            UnitTypeKind::TypeParameter(sym) => {
                let UnitTypeParameterBound::Interface(iface_ty) =
                    typed.signatures().type_parameter(*sym)?.bound()
                else {
                    return None;
                };
                recv_ty = iface_ty;
            }
            UnitTypeKind::Nominal {
                declaration,
                arguments,
            } => {
                resolved_recv = Some((*declaration, arguments.as_slice()));
                break;
            }
            _ => return None,
        }
    }
    let (recv_decl_id, recv_args) = resolved_recv?;
    let recv_nominal = typed.signatures().declaration(recv_decl_id)?.nominal()?;
    let (owner_decl_id, owner_nominal, member) = typed
        .signatures()
        .declarations()
        .iter()
        .find_map(|decl_sig| {
            let nom = decl_sig.nominal()?;
            let m = nom
                .members()
                .iter()
                .find(|m| m.name_span() == target_span)?;
            Some((decl_sig.declaration(), nom, m))
        })?;
    let subst = if recv_decl_id == owner_decl_id {
        if recv_args.is_empty() {
            return None;
        }
        vec![nominal_type_substitutions(owner_nominal, recv_args)]
    } else {
        let iface_args =
            recv_nominal
                .interfaces()
                .iter()
                .find_map(|&ty| match typed.types().get(ty) {
                    Some(UnitTypeKind::Nominal {
                        declaration,
                        arguments,
                    }) if *declaration == owner_decl_id => Some(arguments.as_slice()),
                    _ => None,
                })?;
        if iface_args.is_empty() {
            return None;
        }
        vec![
            nominal_type_substitutions(owner_nominal, iface_args),
            nominal_type_substitutions(recv_nominal, recv_args),
        ]
    };
    let prefix = raw_header.find("fun ").map_or("", |idx| &raw_header[..idx]);
    let tp_prefix = if member.type_parameters().is_empty() {
        String::new()
    } else {
        let tps: Vec<String> = member
            .type_parameters()
            .iter()
            .map(|&tp| {
                let tp_name = names
                    .source_units()
                    .iter()
                    .find(|u| u.source_unit() == tp.source_unit())
                    .and_then(|u| {
                        u.resolution()
                            .symbols()
                            .iter()
                            .find(|s| s.id() == tp.symbol())
                    })
                    .map_or("T", |s| s.name())
                    .to_owned();
                match typed.signatures().type_parameter(tp).map(|d| d.bound()) {
                    Some(UnitTypeParameterBound::Interface(b)) => {
                        format_unit_type_with_substitutions(b, typed, names, &subst)
                            .map_or_else(|| tp_name.clone(), |s| format!("{tp_name} : {s}"))
                    }
                    Some(UnitTypeParameterBound::Capability(c)) => format!("{tp_name} : {c:?}"),
                    _ => tp_name,
                }
            })
            .collect();
        format!("<{}> ", tps.join(", "))
    };
    let params: Vec<String> = member
        .parameters()
        .iter()
        .map(|p| {
            let name = p.name().unwrap_or("_");
            let ty = format_unit_type_with_substitutions(p.ty(), typed, names, &subst)
                .unwrap_or_else(|| "?".to_owned());
            let mode = match p.mode() {
                ParameterMode::Value => "own ",
                ParameterMode::Borrow => "",
                ParameterMode::Inout => "inout ",
            };
            format!("{mode}{name}: {ty}")
        })
        .collect();
    let ret = format_unit_type_with_substitutions(member.return_type(), typed, names, &subst)
        .unwrap_or_else(|| "Unit".to_owned());
    let ret_clause = match member.result_source() {
        CallableResultSource::Borrow(contract) => {
            let origin = match contract.origin() {
                BorrowReturnOrigin::Receiver => "this",
                BorrowReturnOrigin::Parameter(i) => member
                    .parameters()
                    .get(i)
                    .and_then(|p| p.name())
                    .unwrap_or("_"),
            };
            format!("borrow {ret} from {origin}")
        }
        CallableResultSource::Carrier(contract) if contract.from_span().is_some() => {
            let origin = match contract.origin() {
                BorrowReturnOrigin::Receiver => "this",
                BorrowReturnOrigin::Parameter(i) => member
                    .parameters()
                    .get(i)
                    .and_then(|p| p.name())
                    .unwrap_or("_"),
            };
            format!("{ret} from {origin}")
        }
        _ => ret,
    };
    Some(format!(
        "{prefix}fun {tp_prefix}{}({}): {ret_clause}",
        member.name(),
        params.join(", ")
    ))
}
