//! SPEC-0392 §898 `L0129` 不可变容器元素写入 QuickFix：
//! - 局部 `List`/`Map` 经由 `listOf`/`mapOf` 初始化并在下标位置被赋值时，同步升级类型标注与工厂调用为 `MutableList`/`MutableMap` 与 `mutableListOf`/`mutableMapOf`。
//! - 非 `override` 函数参数为 `List`/`Map` 且在下标位置被赋值时，升级参数类型为 `MutableList`/`MutableMap`。
//! - 严格守护 `.size` 只读赋值与 `override` 方法签名，避免引入新的类型或覆盖错误。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::TypeRefId,
    name_resolution::{CompilationUnitNames, Namespace, SourceUnitId, UnitReferenceTarget},
    parser::{Expression, Item, NameMarker, ParsedFile, Statement, TypeRef},
    source::{SourceId, SourceMap, Span},
    type_checking::{CompilationUnitTypes, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    code_actions::{build_single_file_edits, ranges_overlap},
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const IMMUTABLE_CONTAINER_PLACE_CODE: &str = "L0129";

struct ContainerUpgrade {
    ro_type: &'static str,
    mut_type: &'static str,
    ro_factory: &'static str,
    mut_factory: &'static str,
}

/// 为当前文档内与 `requested_range` 重叠的 `L0129` 诊断生成只读容器升级修复。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_immutable_container_l0129_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    else {
        return Ok(());
    };
    let local_var_items: BTreeSet<usize> = parsed
        .ast()
        .statements()
        .iter()
        .filter_map(|(_, stmt)| match stmt.payload() {
            Statement::LocalVariable { declaration } => Some(declaration.index()),
            _ => None,
        })
        .collect();
    let override_fn_items: BTreeSet<usize> = parsed
        .ast()
        .items()
        .iter()
        .filter_map(|(_, node)| match node.payload() {
            Item::Modified {
                modifiers,
                declaration,
            } if modifiers.override_span.is_some() => Some(declaration.index()),
            _ => None,
        })
        .collect();

    let mut emitted: BTreeSet<(usize, usize, String)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != IMMUTABLE_CONTAINER_PLACE_CODE
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let diag_span = diag.primary_span();
        let diag_range = span_range(sources, diag_span)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }

        // Only index assignments (`container[k] = v`) can be fixed by upgrading to a mutable container;
        // `.size = v` is always read-only even on mutable containers.
        let Some(receiver_name_span) = find_index_assignment_receiver_name(parsed, diag_span)
        else {
            continue;
        };
        let Some(sym) = names.references().iter().find_map(|r| {
            (r.source_unit() == source_unit
                && r.span() == receiver_name_span
                && r.namespace() == Some(Namespace::Value))
            .then_some(r.target())
            .and_then(|t| match t {
                UnitReferenceTarget::Symbol(sym) if sym.source_unit() == source_unit => Some(*sym),
                _ => None,
            })
        }) else {
            continue;
        };
        let Some(ty_id) = typed.symbol_type(sym) else {
            continue;
        };
        let Some(upgrade) = container_upgrade_for_type(typed, ty_id) else {
            continue;
        };
        let Some(sym_info) = unit_names
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.id() == sym.symbol())
        else {
            continue;
        };
        let sym_span = sym_info.span();
        if sym_span.source_id() != source_id {
            continue;
        }
        let Some(binding_name) = text.get(sym_span.start()..sym_span.end()) else {
            continue;
        };

        // Case 1: Local variable initialized by a compatible empty factory (`mapOf`/`listOf`).
        if let Some(edits) = build_local_container_upgrade_edits(
            parsed,
            &local_var_items,
            sym_span,
            &upgrade,
            sources,
            text,
        )? {
            let title = format!("Change '{binding_name}' to '{}'", upgrade.mut_type);
            if emitted.insert((sym_span.start(), sym_span.end(), title.clone())) {
                let edit =
                    build_single_file_edits(uri, doc_version, edits, supports_document_changes);
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title,
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(true),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            continue;
        }

        // Case 2: Non-override function parameter annotated with `List<...>` / `Map<...>`.
        if let Some(edits) = build_param_container_upgrade_edits(
            parsed,
            &override_fn_items,
            sym_span,
            &upgrade,
            sources,
            text,
        )? {
            let title = format!(
                "Change parameter '{binding_name}' to '{}'",
                upgrade.mut_type
            );
            if emitted.insert((sym_span.start(), sym_span.end(), title.clone())) {
                let edit =
                    build_single_file_edits(uri, doc_version, edits, supports_document_changes);
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title,
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(true),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
        }
    }

    Ok(())
}

fn find_index_assignment_receiver_name(parsed: &ParsedFile, op_span: Span) -> Option<Span> {
    let exprs = parsed.ast().expressions();
    let target_id = exprs.iter().find_map(|(_, node)| match *node.payload() {
        Expression::Assignment {
            target,
            operator_span,
            ..
        } if operator_span == op_span => Some(target),
        _ => None,
    })?;

    let mut cur = target_id;
    while let Ok(node) = exprs.get(cur) {
        if let Expression::Group { expression } = *node.payload() {
            cur = expression;
        } else {
            break;
        }
    }
    let Expression::Index { receiver, .. } = *exprs.get(cur).ok()?.payload() else {
        return None;
    };
    let mut recv = receiver;
    while let Ok(node) = exprs.get(recv) {
        if let Expression::Group { expression } = *node.payload() {
            recv = expression;
        } else {
            break;
        }
    }
    let recv_node = exprs.get(recv).ok()?;
    matches!(recv_node.payload(), Expression::Name).then_some(recv_node.span())
}

fn container_upgrade_for_type(
    typed: &CompilationUnitTypes,
    ty_id: lang_frontend::type_checking::UnitTypeId,
) -> Option<ContainerUpgrade> {
    let UnitTypeKind::Intrinsic { constructor, .. } = typed.types().get(ty_id)? else {
        return None;
    };
    match format!("{constructor:?}").as_str() {
        "List" => Some(ContainerUpgrade {
            ro_type: "List",
            mut_type: "MutableList",
            ro_factory: "listOf",
            mut_factory: "mutableListOf",
        }),
        "Map" => Some(ContainerUpgrade {
            ro_type: "Map",
            mut_type: "MutableMap",
            ro_factory: "mapOf",
            mut_factory: "mutableMapOf",
        }),
        _ => None,
    }
}

fn build_local_container_upgrade_edits(
    parsed: &ParsedFile,
    local_var_items: &BTreeSet<usize>,
    sym_span: Span,
    upgrade: &ContainerUpgrade,
    sources: &SourceMap,
    text: &str,
) -> Result<Option<Vec<TextEdit>>, PositionMappingError> {
    let exprs = parsed.ast().expressions();
    for (item_id, node) in parsed.ast().items().iter() {
        if !local_var_items.contains(&item_id.index()) {
            continue;
        }
        let Item::Variable {
            name: NameMarker::Present(name_span),
            type_ref,
            initializer,
            ..
        } = *node.payload()
        else {
            continue;
        };
        if name_span != sym_span {
            continue;
        }
        // Only upgrade local bindings whose initializer is a compatible empty `listOf`/`mapOf` call
        // so the resulting code stays 100% well-typed.
        let mut init = initializer;
        while let Ok(init_node) = exprs.get(init) {
            if let Expression::Group { expression } = *init_node.payload() {
                init = expression;
            } else {
                break;
            }
        }
        let Ok(init_node) = exprs.get(init) else {
            return Ok(None);
        };
        let Expression::Call {
            callee, arguments, ..
        } = init_node.payload()
        else {
            return Ok(None);
        };
        if !arguments.is_empty() {
            return Ok(None);
        }
        let Ok(callee_node) = exprs.get(*callee) else {
            return Ok(None);
        };
        if !matches!(callee_node.payload(), Expression::Name)
            || text.get(callee_node.span().start()..callee_node.span().end())
                != Some(upgrade.ro_factory)
        {
            return Ok(None);
        }

        let mut edits = vec![TextEdit::new(
            span_range(sources, callee_node.span())?,
            upgrade.mut_factory.to_owned(),
        )];
        if let Some(tr_id) = type_ref
            && let Some(type_name_span) =
                find_qualified_type_leaf_span(parsed, tr_id, upgrade.ro_type, text)
        {
            edits.push(TextEdit::new(
                span_range(sources, type_name_span)?,
                upgrade.mut_type.to_owned(),
            ));
        }
        return Ok(Some(edits));
    }
    Ok(None)
}

fn build_param_container_upgrade_edits(
    parsed: &ParsedFile,
    override_fn_items: &BTreeSet<usize>,
    sym_span: Span,
    upgrade: &ContainerUpgrade,
    sources: &SourceMap,
    text: &str,
) -> Result<Option<Vec<TextEdit>>, PositionMappingError> {
    for (item_id, node) in parsed.ast().items().iter() {
        let Item::Function { parameters, .. } = node.payload() else {
            continue;
        };
        let Some(param) = parameters
            .iter()
            .find(|p| matches!(p.name, NameMarker::Present(s) if s == sym_span))
        else {
            continue;
        };
        if override_fn_items.contains(&item_id.index()) {
            return Ok(None);
        }
        let Some(type_name_span) =
            find_qualified_type_leaf_span(parsed, param.type_ref, upgrade.ro_type, text)
        else {
            return Ok(None);
        };
        return Ok(Some(vec![TextEdit::new(
            span_range(sources, type_name_span)?,
            upgrade.mut_type.to_owned(),
        )]));
    }
    Ok(None)
}

fn find_qualified_type_leaf_span(
    parsed: &ParsedFile,
    type_ref: TypeRefId,
    expected_name: &str,
    text: &str,
) -> Option<Span> {
    let node = parsed.ast().type_refs().get(type_ref).ok()?;
    let TypeRef::Qualified {
        segments,
        nullable_span: None,
    } = node.payload()
    else {
        return None;
    };
    let last = segments.last()?;
    (text.get(last.name_span.start()..last.name_span.end()) == Some(expected_name))
        .then_some(last.name_span)
}
