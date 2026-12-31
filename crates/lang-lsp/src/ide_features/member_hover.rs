//! 泛型函数与成员方法调用的接收者/调用点类型替换悬停格式化（独立拆分以保持 `ide_features.rs` 精简）。

use std::collections::BTreeMap;

use lang_frontend::{
    ast::ItemId,
    name_resolution::{
        CompilationUnitNames, SourceUnit, SourceUnitId, UnitDeclaration, UnitSymbolId,
    },
    parser::{Expression, Item, NameMarker, ParsedFile, VariableKind},
    source::Span,
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, CompilationUnitTypes, NominalKind, ParameterMode,
        UnitCallableSignature, UnitExpressionId, UnitNominalSignature, UnitTypeId, UnitTypeKind,
        UnitTypeParameterBound,
    },
};

use super::{format_unit_type_for_hover_with_substitutions, nominal_type_substitutions};

pub(super) fn call_type_arguments_at_ref<'a>(
    typed: &'a CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    ref_span: Span,
) -> Option<&'a [UnitTypeId]> {
    for call in typed.calls() {
        let type_args = call.instance().type_arguments();
        if call.expression().source_unit() != source_unit || type_args.is_empty() {
            continue;
        }
        let Ok(node) = parsed
            .ast()
            .expressions()
            .get(call.expression().expression())
        else {
            continue;
        };
        let Expression::Call { mut callee, .. } = *node.payload() else {
            continue;
        };
        while let Ok(callee_node) = parsed.ast().expressions().get(callee) {
            match callee_node.payload() {
                Expression::Group { expression } => callee = *expression,
                Expression::Name if callee_node.span() == ref_span => {
                    return Some(type_args);
                }
                Expression::Member { name_span, .. }
                | Expression::SuperMember { name_span, .. }
                    if *name_span == ref_span =>
                {
                    return Some(type_args);
                }
                _ => break,
            }
        }
    }
    for construction in typed.constructions() {
        let type_args = construction.instance().type_arguments();
        if construction.expression().source_unit() != source_unit || type_args.is_empty() {
            continue;
        }
        let Ok(node) = parsed
            .ast()
            .expressions()
            .get(construction.expression().expression())
        else {
            continue;
        };
        let Expression::Call { mut callee, .. } = *node.payload() else {
            continue;
        };
        while let Ok(callee_node) = parsed.ast().expressions().get(callee) {
            match callee_node.payload() {
                Expression::Group { expression } => callee = *expression,
                Expression::Name if callee_node.span() == ref_span => {
                    return Some(type_args);
                }
                Expression::Member { name_span, .. } if *name_span == ref_span => {
                    return Some(type_args);
                }
                _ => break,
            }
        }
    }
    None
}

pub(super) fn format_substituted_nominal_construction_hover(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    decl_name: &str,
    nominal: &UnitNominalSignature,
    call_type_args: &[UnitTypeId],
    raw_header: &str,
    parsed_decl: Option<(&ParsedFile, ItemId)>,
) -> Option<String> {
    if !matches!(nominal.kind(), NominalKind::Class | NominalKind::ValueClass)
        || call_type_args.is_empty()
        || nominal.type_parameters().len() != call_type_args.len()
    {
        return None;
    }
    let primary_fields = parsed_decl.and_then(|(parsed, root)| {
        let node = parsed.ast().items().get(root).ok()?;
        let payload = match node.payload() {
            Item::Modified { declaration, .. } => {
                parsed.ast().items().get(*declaration).ok()?.payload()
            }
            other => other,
        };
        let Item::Classifier(classifier) = payload else {
            return None;
        };
        classifier
            .primary_constructor
            .as_ref()
            .map(|pc| pc.fields.as_slice())
    });
    let subst = [nominal_type_substitutions(nominal, call_type_args)];
    let kw = match nominal.kind() {
        NominalKind::ValueClass => "value class ",
        _ => "class ",
    };
    let prefix = raw_header.find(kw).map_or("", |idx| &raw_header[..idx]);
    let fields: Vec<String> = nominal
        .fields()
        .iter()
        .map(|f| {
            let ty = format_unit_type_for_hover_with_substitutions(f.ty(), typed, names, &subst)
                .unwrap_or_else(|| "?".to_owned());
            let field_kw = primary_fields
                .and_then(|fs| {
                    fs.iter()
                        .find(|cf| matches!(cf.name, NameMarker::Present(s) if s == f.span()))
                })
                .map_or("val", |cf| match cf.kind {
                    VariableKind::Var => "var",
                    _ => "val",
                });
            format!("{field_kw} {}: {ty}", f.name())
        })
        .collect();
    Some(format!("{prefix}{kw}{decl_name}({})", fields.join(", ")))
}

pub(super) fn format_substituted_top_level_call_hover(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    callable: &UnitCallableSignature,
    call_type_args: &[UnitTypeId],
    raw_header: &str,
) -> Option<String> {
    if call_type_args.is_empty() || callable.type_parameters().len() != call_type_args.len() {
        return None;
    }
    let call_subst: BTreeMap<UnitSymbolId, UnitTypeId> = callable
        .type_parameters()
        .iter()
        .copied()
        .zip(call_type_args.iter().copied())
        .collect();
    Some(format_callable_with_subst(
        typed,
        names,
        callable,
        &[call_subst],
        false,
        raw_header,
    ))
}

pub(super) fn format_substituted_member_hover(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    target_span: Span,
    recv_ty: Option<UnitTypeId>,
    call_type_args: Option<&[UnitTypeId]>,
    raw_header: &str,
) -> Option<String> {
    let (owner_decl_id, owner_nominal, member) = typed
        .signatures()
        .declarations()
        .iter()
        .find_map(|decl_sig| {
            let nom = decl_sig.nominal()?;
            let m = nom
                .members()
                .iter()
                .chain(nom.companion_members().iter())
                .find(|m| m.name_span() == target_span)?;
            Some((decl_sig.declaration(), nom, m))
        })?;

    let mut subst: Vec<BTreeMap<UnitSymbolId, UnitTypeId>> = Vec::new();
    let method_tp_len = member.type_parameters().len();
    let owner_tp_len = owner_nominal.type_parameters().len();
    let method_type_args = call_type_args.and_then(|args| {
        if method_tp_len == 0 {
            None
        } else if args.len() == method_tp_len {
            Some(args)
        } else if args.len() == owner_tp_len + method_tp_len {
            Some(&args[owner_tp_len..])
        } else {
            None
        }
    });
    let instantiated_method_tps = if let Some(args) = method_type_args {
        subst.push(
            member
                .type_parameters()
                .iter()
                .copied()
                .zip(args.iter().copied())
                .collect(),
        );
        true
    } else {
        false
    };

    let mut has_recv_subst = false;
    if let Some(mut cur_recv) = recv_ty {
        let mut resolved_recv = None;
        for _ in 0..8 {
            match typed.types().get(cur_recv)? {
                UnitTypeKind::Nullable(inner)
                | UnitTypeKind::EnumCase { root: inner, .. }
                | UnitTypeKind::StaticSelf(inner) => cur_recv = *inner,
                UnitTypeKind::TypeParameter(sym) => {
                    let UnitTypeParameterBound::Interface(iface_ty) =
                        typed.signatures().type_parameter(*sym)?.bound()
                    else {
                        break;
                    };
                    cur_recv = iface_ty;
                }
                UnitTypeKind::Nominal {
                    declaration,
                    arguments,
                } => {
                    resolved_recv = Some((*declaration, arguments.as_slice()));
                    break;
                }
                _ => break,
            }
        }
        if let Some((recv_decl_id, recv_args)) = resolved_recv
            && let Some(recv_nominal) = typed.signatures().declaration(recv_decl_id)?.nominal()
        {
            if recv_decl_id == owner_decl_id {
                if !recv_args.is_empty() {
                    subst.push(nominal_type_substitutions(owner_nominal, recv_args));
                    has_recv_subst = true;
                }
            } else if let Some(iface_args) =
                recv_nominal
                    .interfaces()
                    .iter()
                    .find_map(|&ty| match typed.types().get(ty) {
                        Some(UnitTypeKind::Nominal {
                            declaration,
                            arguments,
                        }) if *declaration == owner_decl_id => Some(arguments.as_slice()),
                        _ => None,
                    })
                && !iface_args.is_empty()
            {
                subst.push(nominal_type_substitutions(owner_nominal, iface_args));
                subst.push(nominal_type_substitutions(recv_nominal, recv_args));
                has_recv_subst = true;
            }
        }
    }

    if !instantiated_method_tps && !has_recv_subst {
        return None;
    }

    Some(format_callable_with_subst(
        typed,
        names,
        member,
        &subst,
        !instantiated_method_tps,
        raw_header,
    ))
}

fn format_callable_with_subst(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    callable: &UnitCallableSignature,
    subst: &[BTreeMap<UnitSymbolId, UnitTypeId>],
    include_type_params: bool,
    raw_header: &str,
) -> String {
    let prefix = raw_header.find("fun ").map_or("", |idx| &raw_header[..idx]);
    let tp_prefix = if !include_type_params || callable.type_parameters().is_empty() {
        String::new()
    } else {
        let tps: Vec<String> = callable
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
                        format_unit_type_for_hover_with_substitutions(b, typed, names, subst)
                            .map_or_else(|| tp_name.clone(), |s| format!("{tp_name} : {s}"))
                    }
                    Some(UnitTypeParameterBound::Capability(c)) => format!("{tp_name} : {c:?}"),
                    _ => tp_name,
                }
            })
            .collect();
        format!("<{}> ", tps.join(", "))
    };
    let params: Vec<String> = callable
        .parameters()
        .iter()
        .map(|p| {
            let name = p.name().unwrap_or("_");
            let ty = format_unit_type_for_hover_with_substitutions(p.ty(), typed, names, subst)
                .unwrap_or_else(|| "?".to_owned());
            let mode = match p.mode() {
                ParameterMode::Value => "own ",
                ParameterMode::Borrow => "",
                ParameterMode::Inout => "inout ",
            };
            format!("{mode}{name}: {ty}")
        })
        .collect();
    let ret =
        format_unit_type_for_hover_with_substitutions(callable.return_type(), typed, names, subst)
            .unwrap_or_else(|| "Unit".to_owned());
    let ret_clause = match callable.result_source() {
        CallableResultSource::Borrow(contract) => {
            let origin = match contract.origin() {
                BorrowReturnOrigin::Receiver => "this",
                BorrowReturnOrigin::Parameter(i) => callable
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
                BorrowReturnOrigin::Parameter(i) => callable
                    .parameters()
                    .get(i)
                    .and_then(|p| p.name())
                    .unwrap_or("_"),
            };
            format!("{ret} from {origin}")
        }
        _ => ret,
    };
    format!(
        "{prefix}fun {tp_prefix}{}({}): {ret_clause}",
        callable.name(),
        params.join(", ")
    )
}

pub(super) fn intrinsic_member_hover_at(
    snapshot: &crate::unit_analysis_snapshot::UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    offset: usize,
) -> Result<Option<lsp_types::Hover>, crate::position_adapter::PositionMappingError> {
    let Some(typed) = snapshot.typed() else {
        return Ok(None);
    };
    let names = snapshot.name_snapshot().names();
    let sources = snapshot.name_snapshot().sources();
    let Some(unit_meta) = names
        .index()
        .source_units()
        .iter()
        .find(|u| u.id() == source_unit)
    else {
        return Ok(None);
    };
    let source_id = unit_meta.source_id();
    let Some(parsed) = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id)
    else {
        return Ok(None);
    };
    let matched = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(_, node)| match node.payload() {
            Expression::Member {
                receiver,
                name_span,
                ..
            } if name_span.start() <= offset && offset <= name_span.end() => {
                Some((*receiver, *name_span))
            }
            _ => None,
        });
    if let Some((receiver, name_span)) = matched {
        let Some(member_name) = crate::rename::span_slice(sources, name_span) else {
            return Ok(None);
        };
        let Some(recv_ty) = typed.expression_type(
            lang_frontend::type_checking::UnitExpressionId::new(source_unit, receiver),
        ) else {
            return Ok(None);
        };
        let specs =
            crate::completion::intrinsic_members::intrinsic_members_for_type(recv_ty, typed, names);
        let Some(spec) = specs.into_iter().find(|s| s.name == member_name) else {
            return Ok(None);
        };
        let sig = if spec.is_method {
            format!(
                "fun {}({}): {}",
                spec.name,
                spec.params.join(", "),
                spec.result_type
            )
        } else {
            format!("val {}: {}", spec.name, spec.result_type)
        };
        let range = crate::position_adapter::span_range(sources, name_span)?;
        return Ok(Some(lsp_types::Hover {
            contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                kind: lsp_types::MarkupKind::Markdown,
                value: format!("```koven\n{sig}\n```"),
            }),
            range: Some(range),
        }));
    }

    if let Some((expr_id, this_span)) =
        parsed
            .ast()
            .expressions()
            .iter()
            .find_map(|(expr_id, node)| match node.payload() {
                Expression::This
                    if node.span().start() <= offset && offset <= node.span().end() =>
                {
                    Some((expr_id, node.span()))
                }
                _ => None,
            })
        && let Some(raw_ty) = typed.expression_type(
            lang_frontend::type_checking::UnitExpressionId::new(source_unit, expr_id),
        )
    {
        let display_ty = match typed.types().get(raw_ty) {
            Some(UnitTypeKind::StaticSelf(inner)) => *inner,
            _ => raw_ty,
        };
        if let Some(ty_text) =
            format_unit_type_for_hover_with_substitutions(display_ty, typed, names, &[])
        {
            let range = crate::position_adapter::span_range(sources, this_span)?;
            let value = format_receiver_keyword_markdown(
                "this",
                &ty_text,
                display_ty,
                typed,
                names,
                sources,
                snapshot.name_snapshot().parsed_files(),
            );
            return Ok(Some(lsp_types::Hover {
                contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                    kind: lsp_types::MarkupKind::Markdown,
                    value,
                }),
                range: Some(range),
            }));
        }
    }

    if let Some((iface_ref, super_start, super_end)) =
        parsed
            .ast()
            .expressions()
            .iter()
            .find_map(|(_, node)| match node.payload() {
                Expression::SuperMember { interface, .. } => {
                    let s = node.span();
                    let super_end = s.start().saturating_add(5);
                    if s.start() <= offset
                        && offset <= super_end
                        && super_end <= s.end()
                        && sources
                            .source_text(source_id)
                            .ok()
                            .and_then(|t| t.get(s.start()..super_end))
                            == Some("super")
                    {
                        return Some((*interface, s.start(), super_end));
                    }
                    None
                }
                _ => None,
            })
        && let Some(iface_ty) =
            typed
                .type_ref_type(lang_frontend::type_checking::UnitTypeRefId::new(
                    source_unit,
                    iface_ref,
                ))
                .or_else(|| {
                    typed.signatures().type_ref_type(
                        lang_frontend::type_checking::UnitTypeRefId::new(source_unit, iface_ref),
                    )
                })
        && let Some(ty_text) =
            format_unit_type_for_hover_with_substitutions(iface_ty, typed, names, &[])
    {
        let range = lsp_types::Range::new(
            crate::position_adapter::utf16_position(sources, source_id, super_start)?,
            crate::position_adapter::utf16_position(sources, source_id, super_end)?,
        );
        let value = format_receiver_keyword_markdown(
            "super",
            &ty_text,
            iface_ty,
            typed,
            names,
            sources,
            snapshot.name_snapshot().parsed_files(),
        );
        return Ok(Some(lsp_types::Hover {
            contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                kind: lsp_types::MarkupKind::Markdown,
                value,
            }),
            range: Some(range),
        }));
    }

    Ok(None)
}

fn format_receiver_keyword_markdown(
    keyword: &str,
    ty_text: &str,
    ty_id: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    sources: &lang_frontend::source::SourceMap,
    parsed_files: &[ParsedFile],
) -> String {
    let mut parts = vec![format!("```koven\n{keyword}: {ty_text}\n```")];
    let mut cur = ty_id;
    let decl_id = loop {
        match typed.types().get(cur) {
            Some(UnitTypeKind::StaticSelf(inner))
            | Some(UnitTypeKind::Nullable(inner))
            | Some(UnitTypeKind::EnumCase { root: inner, .. }) => cur = *inner,
            Some(UnitTypeKind::Nominal { declaration, .. }) => break Some(*declaration),
            _ => break None,
        }
    };
    if let Some(decl_id) = decl_id
        && let Some(decl) = names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == decl_id)
    {
        let decl_sid = decl.name_span().source_id();
        if let Ok(decl_text) = sources.source_text(decl_sid) {
            let item_span = parsed_files
                .iter()
                .find(|p| p.source_id() == decl_sid)
                .and_then(|p| p.ast().items().get(decl.root()).ok().map(|n| n.span()));
            let header =
                super::extract_declaration_header(decl_text, item_span, decl.name_span().start());
            if !header.is_empty() {
                parts.push(format!("```koven\n{header}\n```"));
            }
        }
        if let Some(doc) = super::doc_comments::doc_for_declaration(sources, parsed_files, decl) {
            parts.push(doc);
        }
    }
    parts.join("\n\n")
}

/// 解析引用点 `ref_span` 处的表达式实例类型、接收者类型与显式调用类型实参，供悬停签名做泛型替换。
pub(super) fn hover_ref_type_context<'a>(
    names: &CompilationUnitNames,
    typed: Option<&'a CompilationUnitTypes>,
    parsed_files: &[ParsedFile],
    source_unit: SourceUnitId,
    ref_span: Span,
) -> (
    Option<UnitTypeId>,
    Option<UnitTypeId>,
    Option<&'a [UnitTypeId]>,
) {
    typed
        .and_then(|t| {
            let parsed = parsed_files
                .iter()
                .find(|p| p.source_id() == ref_span.source_id())?;
            let call_type_args = call_type_arguments_at_ref(t, parsed, source_unit, ref_span);
            let exprs = parsed.ast().expressions();
            let (expr_ty, recv_ty) = exprs
                .iter()
                .find_map(|(expr_id, node)| match node.payload() {
                    Expression::Member {
                        receiver,
                        name_span,
                        ..
                    } if *name_span == ref_span => Some((
                        t.expression_type(UnitExpressionId::new(source_unit, expr_id)),
                        t.expression_type(UnitExpressionId::new(source_unit, *receiver)),
                    )),
                    Expression::SuperMember { name_span, .. } if *name_span == ref_span => {
                        let owner_ty = crate::scope_query::enclosing_instance_nominal_decl(
                            names,
                            parsed,
                            source_unit,
                            ref_span.start(),
                        )
                        .and_then(|d| t.signatures().declaration(d.id()).map(|s| s.ty()));
                        Some((
                            t.expression_type(UnitExpressionId::new(source_unit, expr_id)),
                            owner_ty,
                        ))
                    }
                    _ => None,
                })
                .unwrap_or((None, None));
            let expr_ty = expr_ty.or_else(|| {
                exprs.iter().find_map(|(expr_id, node)| {
                    let Expression::Call { callee, .. } = node.payload() else {
                        return None;
                    };
                    let callee_node = exprs.get(*callee).ok()?;
                    let matches_ref = match callee_node.payload() {
                        Expression::Member { name_span, .. } => *name_span == ref_span,
                        Expression::Name => callee_node.span() == ref_span,
                        _ => false,
                    };
                    matches_ref
                        .then(|| t.expression_type(UnitExpressionId::new(source_unit, expr_id)))
                        .flatten()
                })
            });
            Some((expr_ty, recv_ty, call_type_args))
        })
        .unwrap_or((None, None, None))
}

/// 当同包其他文件存在同名顶层声明（例如同名 `private interface`）时，返回用于区分文件的逻辑路径标签。
pub(super) fn same_package_declaration_file_label(
    names: &CompilationUnitNames,
    decl: &UnitDeclaration,
) -> Option<String> {
    let index = names.index();
    let key = |unit: SourceUnitId| index.source_units()[unit.index()].key();
    let namesakes: Vec<_> = index
        .declarations()
        .iter()
        .filter(|other| {
            other.package() == decl.package()
                && other.name() == decl.name()
                && other.source_unit() != decl.source_unit()
        })
        .map(|other| key(other.source_unit()).logical_path())
        .collect();
    if namesakes.is_empty() {
        return None;
    }
    let own = key(decl.source_unit());
    let path = own.logical_path()?;
    match own.root() {
        Some(root) if namesakes.contains(&Some(path)) => {
            Some(format!("{}:{}", root.as_str(), path.as_str()))
        }
        _ => Some(path.as_str().to_owned()),
    }
}

/// 构造 hover 顶部的包/文件来源行；当目标声明自身或泛型上界涉及同包不同文件的同名声明时附加逻辑路径。
pub(super) fn hover_origin_header(
    names: &CompilationUnitNames,
    typed: Option<&CompilationUnitTypes>,
    target_source: &SourceUnit,
    target_span: Span,
) -> Option<String> {
    let pkg = names
        .index()
        .packages()
        .get(target_source.package().index())
        .and_then(|pkg| pkg.name())
        .filter(|name| !name.is_default())
        .map(|name| name.segments().join("."));

    let file = names
        .index()
        .declarations()
        .iter()
        .find(|d| d.source_unit() == target_source.id() && d.name_span() == target_span)
        .and_then(|decl| {
            if let Some(label) = same_package_declaration_file_label(names, decl) {
                return Some(label);
            }
            let typed = typed?;
            let sig = typed.signatures().declaration(decl.id())?;
            let type_params: &[UnitSymbolId] = if let Some(callable) = sig.callable() {
                callable.type_parameters()
            } else if let Some(nominal) = sig.nominal() {
                nominal.type_parameters()
            } else {
                return None;
            };
            let has_ambiguous_bound = type_params.iter().any(|&tp| {
                let Some(UnitTypeParameterBound::Interface(iface_ty)) =
                    typed.signatures().type_parameter(tp).map(|d| d.bound())
                else {
                    return false;
                };
                let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(iface_ty)
                else {
                    return false;
                };
                names
                    .index()
                    .declarations()
                    .get(declaration.index())
                    .and_then(|bound_decl| same_package_declaration_file_label(names, bound_decl))
                    .is_some()
            });
            if !has_ambiguous_bound {
                return None;
            }
            target_source
                .key()
                .logical_path()
                .map(|path| path.as_str().to_owned())
        });

    match (pkg, file) {
        (Some(pkg), Some(file)) => Some(format!("`package {pkg}` (`{file}`)")),
        (Some(pkg), None) => Some(format!("`package {pkg}`")),
        (None, Some(file)) => Some(format!("`{file}`")),
        (None, None) => None,
    }
}
