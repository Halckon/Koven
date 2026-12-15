//! SPEC-0392 §891 `L0137` 借用闭包逃逸 QuickFix：
//! - 为逃逸的普通借用闭包在 `{` 前补充 `move `（`Add 'move' to closure`）。
//! - 严格守护捕获 `this`/成员、借用非 `Copyable` 参数或后续仍被使用的自有捕获，防止将 `L0137` 转化为 `L0138`/`L0131`。

use std::collections::BTreeSet;

use lang_frontend::{
    diagnostic::DiagnosticDetail,
    name_resolution::{
        CompilationUnitNames, DeclarationId, Namespace, SourceUnitId, UnitReferenceTarget,
        UnitSymbolId,
    },
    parser::{
        Expression, Item, NameMarker, ParameterModeMarker, ParsedFile, Statement, VariableKind,
    },
    source::{SourceId, SourceMap, Span},
    type_checking::{CompilationUnitTypes, Copyability},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    code_actions::{build_single_file_edit, ranges_overlap},
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const BORROWED_CLOSURE_ESCAPE_CODE: &str = "L0137";

/// 为当前文档内与 `requested_range` 重叠的 `L0137` 诊断生成 `Add 'move' to closure` 修复。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_borrowed_closure_l0137_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut emitted: BTreeSet<usize> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != BORROWED_CLOSURE_ESCAPE_CODE
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let diag_span = diag.primary_span();
        let label_span = diag.details().iter().find_map(|detail| match detail {
            DiagnosticDetail::Label(label)
                if label.message() == "borrowed closure formed here"
                    && label.span().source_id() == source_id =>
            {
                Some(label.span())
            }
            _ => None,
        });
        let lambda_span = label_span.unwrap_or(diag_span);
        let diag_range = span_range(sources, diag_span)?;
        let lambda_range = span_range(sources, lambda_span)?;
        if !ranges_overlap(diag_range, requested_range)
            && !ranges_overlap(lambda_range, requested_range)
        {
            continue;
        }

        let Some(opener_span) = find_non_move_lambda_opener(parsed, lambda_span) else {
            continue;
        };
        if opener_span.source_id() != source_id {
            continue;
        }
        if !can_safely_add_move(parsed, names, typed, source_unit, source_id, lambda_span) {
            continue;
        }
        if !emitted.insert(opener_span.start()) {
            continue;
        }
        let insert_pos = utf16_position(sources, source_id, opener_span.start())?;
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(Range::new(insert_pos, insert_pos), "move ".to_owned()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Add 'move' to closure".to_owned(),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn find_non_move_lambda_opener(parsed: &ParsedFile, lambda_span: Span) -> Option<Span> {
    parsed.ast().expressions().iter().find_map(|(_, node)| {
        if node.span() != lambda_span {
            return None;
        }
        match node.payload() {
            Expression::Lambda {
                move_span: None,
                opener_span,
                ..
            } => Some(*opener_span),
            _ => None,
        }
    })
}

fn span_key(span: Span) -> (usize, usize) {
    (span.start(), span.end())
}

fn can_safely_add_move(
    parsed: &ParsedFile,
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    source_id: SourceId,
    lambda_span: Span,
) -> bool {
    let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    else {
        return false;
    };

    let classifier_member_spans = collect_classifier_member_name_spans(parsed);
    let owned_symbol_spans = collect_owned_binding_spans(parsed);
    let enclosing_fn_span = find_enclosing_callable_span(parsed, lambda_span);

    for (_, expr_node) in parsed.ast().expressions().iter() {
        let span = expr_node.span();
        if span.start() < lambda_span.start() || span.end() > lambda_span.end() {
            continue;
        }
        match expr_node.payload() {
            Expression::This | Expression::SuperMember { .. } => return false,
            Expression::Name => {
                let Some(reference) = names.references().iter().find(|r| {
                    r.source_unit() == source_unit
                        && r.span() == span
                        && r.namespace() == Some(Namespace::Value)
                }) else {
                    continue;
                };
                match reference.target() {
                    UnitReferenceTarget::Declaration(decl_id) => {
                        if is_classifier_member_decl(
                            *decl_id,
                            names,
                            source_id,
                            &classifier_member_spans,
                        ) {
                            return false;
                        }
                    }
                    UnitReferenceTarget::OverloadSet(decls) => {
                        if decls.iter().any(|decl_id| {
                            is_classifier_member_decl(
                                *decl_id,
                                names,
                                source_id,
                                &classifier_member_spans,
                            )
                        }) {
                            return false;
                        }
                    }
                    UnitReferenceTarget::Symbol(sym) => {
                        let sym = *sym;
                        if sym.source_unit() != source_unit {
                            return false;
                        }
                        let Some(sym_info) = unit_names
                            .resolution()
                            .symbols()
                            .iter()
                            .find(|s| s.id() == sym.symbol())
                        else {
                            return false;
                        };
                        let sym_span = sym_info.span();
                        // Declared inside the lambda (parameter or local) -> not captured.
                        if sym_span.start() >= lambda_span.start()
                            && sym_span.end() <= lambda_span.end()
                        {
                            continue;
                        }
                        // Implicit `this.field` capture -> `move` closure rejects with L0138.
                        if classifier_member_spans.contains(&span_key(sym_span)) {
                            return false;
                        }
                        let Some(ty) = typed.symbol_type(sym) else {
                            return false;
                        };
                        if typed.copyability(ty) == Copyability::Copyable {
                            continue;
                        }
                        // Non-Copyable capture requires an owned outer binding (not borrowed param / `borrow val`).
                        if !owned_symbol_spans.contains(&span_key(sym_span)) {
                            return false;
                        }
                        // Guard against turning L0137 into L0131 if the moved binding is referenced after the lambda.
                        if symbol_used_after_lambda(
                            names,
                            source_unit,
                            sym,
                            lambda_span,
                            enclosing_fn_span,
                        ) {
                            return false;
                        }
                    }
                    UnitReferenceTarget::Symbols(_) => return false,
                    UnitReferenceTarget::Package(_)
                    | UnitReferenceTarget::External(_)
                    | UnitReferenceTarget::ExternalOverloadSet(_)
                    | UnitReferenceTarget::LaterLocal(_)
                    | UnitReferenceTarget::Unresolved => {}
                }
            }
            _ => {}
        }
    }

    true
}

fn collect_classifier_member_name_spans(parsed: &ParsedFile) -> BTreeSet<(usize, usize)> {
    let mut spans = BTreeSet::new();
    for (_, node) in parsed.ast().items().iter() {
        let Item::Classifier(classifier) = node.payload() else {
            continue;
        };
        if let Some(ctor) = &classifier.primary_constructor {
            for field in &ctor.fields {
                if let NameMarker::Present(span) = field.name {
                    spans.insert(span_key(span));
                }
            }
        }
        if let Some(body) = &classifier.body {
            for &member_id in &body.members {
                let Ok(member_node) = parsed.ast().items().get(member_id) else {
                    continue;
                };
                let inner_id = match member_node.payload() {
                    Item::Modified { declaration, .. } => *declaration,
                    _ => member_id,
                };
                let Ok(inner) = parsed.ast().items().get(inner_id) else {
                    continue;
                };
                match inner.payload() {
                    Item::Function {
                        name: NameMarker::Present(span),
                        ..
                    }
                    | Item::Variable {
                        name: NameMarker::Present(span),
                        ..
                    } => {
                        spans.insert(span_key(*span));
                    }
                    _ => {}
                }
            }
        }
    }
    spans
}

fn is_classifier_member_decl(
    decl_id: DeclarationId,
    names: &CompilationUnitNames,
    source_id: SourceId,
    member_name_spans: &BTreeSet<(usize, usize)>,
) -> bool {
    names
        .index()
        .declarations()
        .iter()
        .find(|d| d.id() == decl_id)
        .is_some_and(|d| {
            d.name_span().source_id() == source_id
                && member_name_spans.contains(&span_key(d.name_span()))
        })
}

fn collect_owned_binding_spans(parsed: &ParsedFile) -> BTreeSet<(usize, usize)> {
    let mut spans = BTreeSet::new();
    let local_var_items: BTreeSet<usize> = parsed
        .ast()
        .statements()
        .iter()
        .filter_map(|(_, stmt)| match stmt.payload() {
            Statement::LocalVariable { declaration } => Some(declaration.index()),
            _ => None,
        })
        .collect();

    for (item_id, node) in parsed.ast().items().iter() {
        match node.payload() {
            Item::Variable {
                kind: VariableKind::Val | VariableKind::Var,
                name: NameMarker::Present(name_span),
                ..
            } if local_var_items.contains(&item_id.index()) => {
                spans.insert(span_key(*name_span));
            }
            Item::Function { parameters, .. } => {
                for param in parameters {
                    if matches!(param.mode_marker, Some(ParameterModeMarker::Own(_)))
                        && let NameMarker::Present(name_span) = param.name
                    {
                        spans.insert(span_key(name_span));
                    }
                }
            }
            _ => {}
        }
    }

    for (_, stmt) in parsed.ast().statements().iter() {
        if let Statement::LocalDestructuring { bindings, .. } = stmt.payload() {
            for binding in bindings {
                if let NameMarker::Present(span) = binding {
                    spans.insert(span_key(*span));
                }
            }
        }
    }

    spans
}

fn find_enclosing_callable_span(parsed: &ParsedFile, lambda_span: Span) -> Option<Span> {
    parsed
        .ast()
        .items()
        .iter()
        .filter_map(|(_, node)| {
            matches!(node.payload(), Item::Function { .. } | Item::Deinit { .. })
                .then_some(node.span())
        })
        .filter(|span| span.start() <= lambda_span.start() && lambda_span.end() <= span.end())
        .min_by_key(|span| span.end().saturating_sub(span.start()))
}

fn symbol_used_after_lambda(
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    sym: UnitSymbolId,
    lambda_span: Span,
    enclosing_fn_span: Option<Span>,
) -> bool {
    names.references().iter().any(|r| {
        if r.source_unit() != source_unit || *r.target() != UnitReferenceTarget::Symbol(sym) {
            return false;
        }
        let span = r.span();
        if span.start() < lambda_span.end() {
            return false;
        }
        enclosing_fn_span
            .is_none_or(|fn_span| span.start() >= fn_span.start() && span.end() <= fn_span.end())
    })
}
