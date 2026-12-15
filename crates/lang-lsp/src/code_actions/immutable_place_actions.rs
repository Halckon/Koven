//! SPEC-0392 §882 `L0134` 不可变目标写入 QuickFix：
//! - 局部 `val` 变量写入 / `&x` 传入 / `inout` 方法调用：`Change '<name>' from 'val' to 'var'`
//! - 主构造器 `val` 字段写入：`Change field '<name>' from 'val' to 'var'`
//! - 非 `override` 实例方法在 `this` 上执行可变操作：`Make method receiver 'inout'`

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    diagnostic::DiagnosticDetail,
    name_resolution::{CompilationUnitNames, Namespace, SourceUnitId, UnitReferenceTarget},
    parser::{
        ClassifierKind, DeclarationModifiers, Expression, Item, NameMarker, ParameterModeMarker,
        ParsedFile, Statement, VariableKind,
    },
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::{build_single_file_edit, ranges_overlap};

const IMMUTABLE_INOUT_PLACE_CODE: &str = "L0134";

/// 为当前文档内与 `requested_range` 重叠的 `L0134` 诊断生成可变性升级 QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_immutable_place_l0134_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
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
    let local_var_items: BTreeSet<usize> = parsed
        .ast()
        .statements()
        .iter()
        .filter_map(|(_, stmt)| match stmt.payload() {
            Statement::LocalVariable { declaration } => Some(declaration.index()),
            _ => None,
        })
        .collect();
    let instance_methods = collect_instance_methods(parsed);
    let mut emitted: BTreeSet<(usize, usize, String)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != IMMUTABLE_INOUT_PLACE_CODE
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let diag_span = diag.primary_span();
        let diag_range = span_range(sources, diag_span)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }

        // Case 1: `receiver capability declared here` -> upgrade method receiver to `inout`.
        let receiver_label = diag.details().iter().find_map(|detail| match detail {
            DiagnosticDetail::Label(label)
                if label.message() == "receiver capability declared here" =>
            {
                Some(label.span())
            }
            _ => None,
        });
        if let Some(label_span) = receiver_label
            && label_span.source_id() == source_id
            && let Some(method) = instance_methods.iter().find(|m| m.name_span == label_span)
        {
            maybe_emit_inout_receiver(
                method,
                sources,
                source_id,
                uri,
                doc_version,
                supports_document_changes,
                &mut emitted,
                actions,
            )?;
            continue;
        }

        // Case 2: `immutable binding declared here` -> local `val`, `ClassField` `val`,
        // or mutable `ClassField` accessed through an immutable root (`val` local or borrow `this`).
        let binding_label = diag.details().iter().find_map(|detail| match detail {
            DiagnosticDetail::Label(label)
                if label.message() == "immutable binding declared here" =>
            {
                Some(label.span())
            }
            _ => None,
        });
        let Some(label_span) = binding_label else {
            continue;
        };
        if label_span.source_id() != source_id {
            continue;
        }

        // 2a. Local `val` binding.
        if let Some((kw_start, kw_end, var_name)) =
            find_local_val_by_name_span(parsed, &local_var_items, label_span, text)
        {
            emit_val_to_var_action(
                format!("Change '{var_name}' from 'val' to 'var'"),
                kw_start,
                kw_end,
                sources,
                source_id,
                uri,
                doc_version,
                supports_document_changes,
                &mut emitted,
                actions,
            )?;
            continue;
        }

        // 2b. Primary-constructor `ClassField`.
        if let Some((field_kind, kw_span, field_name)) =
            find_class_field_by_name_span(parsed, label_span, text)
        {
            if field_kind == VariableKind::Val {
                if text.get(kw_span.start()..kw_span.end()) == Some("val") {
                    emit_val_to_var_action(
                        format!("Change field '{field_name}' from 'val' to 'var'"),
                        kw_span.start(),
                        kw_span.end(),
                        sources,
                        source_id,
                        uri,
                        doc_version,
                        supports_document_changes,
                        &mut emitted,
                        actions,
                    )?;
                }
                continue;
            }
            // Field is already `var`, so immutability comes from the root object (`this` or a local `val`).
            if let Some(root_expr) = find_root_place_expr_for_span(parsed, diag_span) {
                let Ok(root_node) = parsed.ast().expressions().get(root_expr) else {
                    continue;
                };
                match root_node.payload() {
                    Expression::This => {
                        if let Some(method) =
                            find_enclosing_instance_method(&instance_methods, diag_span)
                        {
                            maybe_emit_inout_receiver(
                                method,
                                sources,
                                source_id,
                                uri,
                                doc_version,
                                supports_document_changes,
                                &mut emitted,
                                actions,
                            )?;
                        }
                    }
                    Expression::Name => {
                        if let Some(root_sym_span) =
                            resolve_local_symbol_span(names, source_unit, root_node.span())
                        {
                            if root_sym_span == label_span {
                                // Implicit `this.field` access inside a method body.
                                if let Some(method) =
                                    find_enclosing_instance_method(&instance_methods, diag_span)
                                {
                                    maybe_emit_inout_receiver(
                                        method,
                                        sources,
                                        source_id,
                                        uri,
                                        doc_version,
                                        supports_document_changes,
                                        &mut emitted,
                                        actions,
                                    )?;
                                }
                            } else if let Some((kw_start, kw_end, var_name)) =
                                find_local_val_by_name_span(
                                    parsed,
                                    &local_var_items,
                                    root_sym_span,
                                    text,
                                )
                            {
                                emit_val_to_var_action(
                                    format!("Change '{var_name}' from 'val' to 'var'"),
                                    kw_start,
                                    kw_end,
                                    sources,
                                    source_id,
                                    uri,
                                    doc_version,
                                    supports_document_changes,
                                    &mut emitted,
                                    actions,
                                )?;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(())
}

struct InstanceMethodInfo {
    full_span: Span,
    fn_start: usize,
    name_span: Span,
    modifiers: DeclarationModifiers,
    allows_inout_receiver: bool,
}

fn collect_instance_methods(parsed: &ParsedFile) -> Vec<InstanceMethodInfo> {
    let mut out = Vec::new();
    for (_, node) in parsed.ast().items().iter() {
        let Item::Classifier(classifier) = node.payload() else {
            continue;
        };
        let allows_inout_receiver = matches!(
            classifier.kind,
            ClassifierKind::Class { .. } | ClassifierKind::ValueClass { .. }
        );
        let Some(body) = &classifier.body else {
            continue;
        };
        for &member_id in &body.members {
            let Ok(member_node) = parsed.ast().items().get(member_id) else {
                continue;
            };
            let (modifiers, inner_id) = match member_node.payload() {
                Item::Modified {
                    modifiers,
                    declaration,
                } => (*modifiers, *declaration),
                _ => (DeclarationModifiers::default(), member_id),
            };
            let Ok(inner_node) = parsed.ast().items().get(inner_id) else {
                continue;
            };
            let Item::Function {
                name: NameMarker::Present(name_span),
                ..
            } = inner_node.payload()
            else {
                continue;
            };
            out.push(InstanceMethodInfo {
                full_span: member_node.span(),
                fn_start: inner_node.span().start(),
                name_span: *name_span,
                modifiers,
                allows_inout_receiver,
            });
        }
    }
    out
}

fn find_enclosing_instance_method(
    methods: &[InstanceMethodInfo],
    span: Span,
) -> Option<&InstanceMethodInfo> {
    methods
        .iter()
        .filter(|m| m.full_span.start() <= span.start() && span.end() <= m.full_span.end())
        .min_by_key(|m| m.full_span.end().saturating_sub(m.full_span.start()))
}

#[allow(clippy::too_many_arguments)]
fn maybe_emit_inout_receiver(
    method: &InstanceMethodInfo,
    sources: &SourceMap,
    source_id: SourceId,
    uri: &Uri,
    doc_version: Option<i32>,
    supports_document_changes: bool,
    emitted: &mut BTreeSet<(usize, usize, String)>,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    if !method.allows_inout_receiver || method.modifiers.override_span.is_some() {
        return Ok(());
    }
    let (edit_start, edit_end, new_text) = match method.modifiers.receiver_mode {
        None => (method.fn_start, method.fn_start, "inout ".to_owned()),
        Some(ParameterModeMarker::Borrow(borrow_span)) => {
            (borrow_span.start(), borrow_span.end(), "inout".to_owned())
        }
        Some(ParameterModeMarker::Own(_) | ParameterModeMarker::Inout(_)) => return Ok(()),
    };
    let title = "Make method receiver 'inout'".to_owned();
    if !emitted.insert((edit_start, edit_end, title.clone())) {
        return Ok(());
    }
    let start_pos = utf16_position(sources, source_id, edit_start)?;
    let end_pos = utf16_position(sources, source_id, edit_end)?;
    let edit = build_single_file_edit(
        uri,
        doc_version,
        TextEdit::new(Range::new(start_pos, end_pos), new_text),
        supports_document_changes,
    );
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title,
        kind: Some(CodeActionKind::QUICKFIX),
        is_preferred: Some(true),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_val_to_var_action(
    title: String,
    kw_start: usize,
    kw_end: usize,
    sources: &SourceMap,
    source_id: SourceId,
    uri: &Uri,
    doc_version: Option<i32>,
    supports_document_changes: bool,
    emitted: &mut BTreeSet<(usize, usize, String)>,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    if !emitted.insert((kw_start, kw_end, title.clone())) {
        return Ok(());
    }
    let start_pos = utf16_position(sources, source_id, kw_start)?;
    let end_pos = utf16_position(sources, source_id, kw_end)?;
    let edit = build_single_file_edit(
        uri,
        doc_version,
        TextEdit::new(Range::new(start_pos, end_pos), "var".to_owned()),
        supports_document_changes,
    );
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title,
        kind: Some(CodeActionKind::QUICKFIX),
        is_preferred: Some(true),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

fn find_local_val_by_name_span(
    parsed: &ParsedFile,
    local_var_items: &BTreeSet<usize>,
    name_span: Span,
    text: &str,
) -> Option<(usize, usize, String)> {
    for (item_id, node) in parsed.ast().items().iter() {
        if !local_var_items.contains(&item_id.index()) {
            continue;
        }
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(decl_name_span),
            ..
        } = node.payload()
        else {
            continue;
        };
        if *decl_name_span != name_span {
            continue;
        }
        let kw_start = node.span().start();
        let kw_end = kw_start + 3;
        if text.get(kw_start..kw_end) != Some("val") {
            continue;
        }
        let var_name = text.get(decl_name_span.start()..decl_name_span.end())?;
        return Some((kw_start, kw_end, var_name.to_owned()));
    }
    None
}

fn find_class_field_by_name_span(
    parsed: &ParsedFile,
    name_span: Span,
    text: &str,
) -> Option<(VariableKind, Span, String)> {
    for (_, node) in parsed.ast().items().iter() {
        let Item::Classifier(classifier) = node.payload() else {
            continue;
        };
        let Some(ctor) = &classifier.primary_constructor else {
            continue;
        };
        for field in &ctor.fields {
            if let NameMarker::Present(field_name_span) = field.name
                && field_name_span == name_span
            {
                let field_name = text.get(field_name_span.start()..field_name_span.end())?;
                return Some((field.kind, field.keyword_span, field_name.to_owned()));
            }
        }
    }
    None
}

fn find_root_place_expr_for_span(parsed: &ParsedFile, target_span: Span) -> Option<ExpressionId> {
    let exprs = parsed.ast().expressions();
    let (mut current, _) = exprs.iter().find(|(_, node)| node.span() == target_span)?;
    loop {
        let Ok(node) = exprs.get(current) else {
            return None;
        };
        match node.payload() {
            Expression::Group { expression } => current = *expression,
            Expression::Member { receiver, .. } => current = *receiver,
            Expression::Index { receiver, .. } => current = *receiver,
            _ => return Some(current),
        }
    }
}

fn resolve_local_symbol_span(
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    ref_span: Span,
) -> Option<Span> {
    let target = names.references().iter().find_map(|r| {
        (r.source_unit() == source_unit
            && r.span() == ref_span
            && r.namespace() == Some(Namespace::Value))
        .then_some(r.target())
    })?;
    let UnitReferenceTarget::Symbol(sym) = target else {
        return None;
    };
    if sym.source_unit() != source_unit {
        return None;
    }
    names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
        .and_then(|u| {
            u.resolution()
                .symbols()
                .iter()
                .find(|s| s.id() == sym.symbol())
        })
        .map(|s| s.span())
}
