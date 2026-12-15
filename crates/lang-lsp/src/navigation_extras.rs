//! P3 导航与编辑辅助：`textDocument/documentHighlight`、`textDocument/foldingRange`、`textDocument/typeDefinition`、`textDocument/selectionRange` 与 Call/Type Hierarchy。

pub(crate) mod call_hierarchy;
pub(crate) mod code_lens;
mod control_flow_highlights;
pub(crate) mod declaration;
pub(crate) mod document_links;
pub(crate) mod linked_editing;
pub(crate) mod selection_range;
pub(crate) mod type_hierarchy;

use std::collections::BTreeSet;

use lang_frontend::{
    lexer::{LexemeKind, TriviaKind, lex},
    name_resolution::{Namespace, SourceUnitId, UnitSymbolId},
    parser::{Expression, Item, ParameterModeMarker, ParsedFile, Statement},
    source::{SourceId, Span},
    type_checking::{
        CompilationUnitTypes, IntrinsicTypeConstructor, ParameterMode, UnitExpressionId,
        UnitTypeId, UnitTypeKind, UnitTypeParameterBound, UnitTypeRefId,
    },
};
use lsp_types::{
    DocumentHighlight, DocumentHighlightKind, FoldingRange, FoldingRangeKind,
    GotoDefinitionResponse, Location, Uri,
};

use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 计算当前文件内同一符号的全部高亮出现位置（区分 `WRITE` 声明/赋值目标与 `READ` 读取）。
pub(crate) fn document_highlights(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    offset: usize,
) -> Result<Vec<DocumentHighlight>, PositionMappingError> {
    let sources = snapshot.name_snapshot().sources();
    let parsed_file = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id);

    let write_spans = collect_write_spans(snapshot, parsed_file, source_unit, source_id);
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();

    for target in snapshot
        .definitions()
        .references_at(source_unit, offset, true)
    {
        if target.source_unit != source_unit || target.span.source_id() != source_id {
            continue;
        }
        let key = (target.span.start(), target.span.end());
        if !seen.insert(key) {
            continue;
        }
        let range = span_range(sources, target.span)?;
        let kind = if write_spans.contains(&key) {
            DocumentHighlightKind::WRITE
        } else {
            DocumentHighlightKind::READ
        };
        out.push(DocumentHighlight {
            range,
            kind: Some(kind),
        });
    }

    if out.is_empty()
        && let Some(parsed) = parsed_file
        && let Some(this_scope) = this_expression_scope_at(parsed, offset)
    {
        for (_, node) in parsed.ast().expressions().iter() {
            if !matches!(node.payload(), Expression::This) {
                continue;
            }
            let span = node.span();
            if span.source_id() != source_id
                || enclosing_this_scope(parsed, span.start()) != Some(this_scope)
            {
                continue;
            }
            let key = (span.start(), span.end());
            if !seen.insert(key) {
                continue;
            }
            let range = span_range(sources, span)?;
            let kind = if write_spans.contains(&key) {
                DocumentHighlightKind::WRITE
            } else {
                DocumentHighlightKind::READ
            };
            out.push(DocumentHighlight {
                range,
                kind: Some(kind),
            });
        }
    }

    if out.is_empty()
        && let Some(parsed) = parsed_file
    {
        out = control_flow_highlights::control_flow_highlights(parsed, sources, source_id, offset)?;
    }

    out.sort_by(|a, b| {
        (
            a.range.start.line,
            a.range.start.character,
            a.range.end.line,
            a.range.end.character,
        )
            .cmp(&(
                b.range.start.line,
                b.range.start.character,
                b.range.end.line,
                b.range.end.character,
            ))
    });
    Ok(out)
}

fn this_expression_scope_at(parsed: &ParsedFile, offset: usize) -> Option<(usize, usize)> {
    let on_this = parsed.ast().expressions().iter().any(|(_, node)| {
        matches!(node.payload(), Expression::This)
            && node.span().start() <= offset
            && offset <= node.span().end()
    });
    on_this.then(|| enclosing_this_scope(parsed, offset))?
}

fn enclosing_this_scope(parsed: &ParsedFile, offset: usize) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for (_, node) in parsed.ast().items().iter() {
        if !matches!(
            node.payload(),
            Item::Function { .. } | Item::Deinit { .. } | Item::Classifier(_) | Item::Companion(_)
        ) {
            continue;
        }
        let s = node.span();
        if s.start() <= offset && offset <= s.end() {
            let cand = (s.start(), s.end());
            if best.is_none_or(|b| cand.1.saturating_sub(cand.0) < b.1.saturating_sub(b.0)) {
                best = Some(cand);
            }
        }
    }
    best
}

fn record_write_target(
    parsed: &ParsedFile,
    mut target: lang_frontend::ast::ExpressionId,
    writes: &mut BTreeSet<(usize, usize)>,
) {
    while let Ok(target_node) = parsed.ast().expressions().get(target) {
        match target_node.payload() {
            Expression::Group { expression } => target = *expression,
            Expression::Index { receiver, .. } => target = *receiver,
            Expression::NonNullAssert { operand, .. } => target = *operand,
            Expression::Name | Expression::This => {
                let s = target_node.span();
                writes.insert((s.start(), s.end()));
                break;
            }
            Expression::Member { name_span, .. } => {
                writes.insert((name_span.start(), name_span.end()));
                break;
            }
            _ => break,
        }
    }
}

/// 收集当前文件内所有赋值左侧、`inout` 实参与 `inout fun` 接收者写入位置的 `(start, end)` 字节范围。
pub(crate) fn collect_assignment_write_spans(
    parsed_file: Option<&ParsedFile>,
    typed: Option<&CompilationUnitTypes>,
    source_unit: SourceUnitId,
) -> BTreeSet<(usize, usize)> {
    let mut writes = BTreeSet::new();
    if let Some(parsed) = parsed_file {
        for (_, node) in parsed.ast().expressions().iter() {
            match node.payload() {
                &Expression::Assignment { target, .. } => {
                    record_write_target(parsed, target, &mut writes);
                }
                Expression::Call { arguments, .. } => {
                    for arg in arguments {
                        if matches!(arg.mode_marker, Some(ParameterModeMarker::Inout(_))) {
                            record_write_target(parsed, arg.value, &mut writes);
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(typed) = typed {
            for call in typed.calls() {
                if call.expression().source_unit() != source_unit {
                    continue;
                }
                let Some(callable) =
                    crate::definition::callable_signature_for_target(typed, call.target())
                else {
                    continue;
                };
                if callable.receiver().map(|r| r.mode()) != Some(ParameterMode::Inout) {
                    continue;
                }
                let Ok(call_node) = parsed
                    .ast()
                    .expressions()
                    .get(call.expression().expression())
                else {
                    continue;
                };
                let Expression::Call { mut callee, .. } = *call_node.payload() else {
                    continue;
                };
                while let Ok(callee_node) = parsed.ast().expressions().get(callee) {
                    match callee_node.payload() {
                        Expression::Group { expression } => callee = *expression,
                        Expression::Member { receiver, .. } => {
                            record_write_target(parsed, *receiver, &mut writes);
                            break;
                        }
                        _ => break,
                    }
                }
            }
            for recv in typed
                .container_appends()
                .iter()
                .map(|d| d.receiver())
                .chain(typed.container_clears().iter().map(|d| d.receiver()))
                .chain(typed.container_remove_ats().iter().map(|d| d.receiver()))
                .chain(typed.container_remove_lasts().iter().map(|d| d.receiver()))
                .chain(typed.container_remove_firsts().iter().map(|d| d.receiver()))
                .chain(typed.container_insert_ats().iter().map(|d| d.receiver()))
                .chain(typed.map_puts().iter().map(|d| d.receiver()))
                .chain(typed.map_removes().iter().map(|d| d.receiver()))
            {
                if recv.source_unit() == source_unit {
                    record_write_target(parsed, recv.expression(), &mut writes);
                }
            }
        }
    }
    writes
}

fn collect_write_spans(
    snapshot: &UnitAnalysisSnapshot,
    parsed_file: Option<&ParsedFile>,
    source_unit: SourceUnitId,
    source_id: SourceId,
) -> BTreeSet<(usize, usize)> {
    let mut writes = collect_assignment_write_spans(parsed_file, snapshot.typed(), source_unit);
    let names = snapshot.name_snapshot().names();
    for decl in names.index().declarations() {
        if decl.source_unit() == source_unit && decl.name_span().source_id() == source_id {
            writes.insert((decl.name_span().start(), decl.name_span().end()));
        }
    }
    if let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    {
        for sym in unit_names.resolution().symbols() {
            if !sym.is_synthetic() && sym.span().source_id() == source_id {
                writes.insert((sym.span().start(), sym.span().end()));
            }
        }
    }
    writes
}

/// 为单个源码文件构造确定性的代码折叠区域（导入块、多行/连续注释、类型/伴生/函数/控制流块）。
pub(crate) fn folding_ranges(
    snapshot: &UnitAnalysisSnapshot,
    source_id: SourceId,
) -> Result<Vec<FoldingRange>, PositionMappingError> {
    let sources = snapshot.name_snapshot().sources();
    let parsed_file = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id);
    let mut seen: BTreeSet<(u32, u32)> = BTreeSet::new();
    let mut out = Vec::new();

    // 1. Imports block (`FoldingRangeKind::Imports`).
    if let Some(parsed) = parsed_file
        && parsed.imports().len() >= 2
    {
        let first = parsed.imports()[0].span;
        let last = parsed.imports()[parsed.imports().len() - 1].span;
        let start_line = span_range(sources, first)?.start.line;
        let end_line = span_range(sources, last)?.end.line;
        if end_line > start_line && seen.insert((start_line, end_line)) {
            out.push(FoldingRange {
                start_line,
                start_character: None,
                end_line,
                end_character: None,
                kind: Some(FoldingRangeKind::Imports),
                collapsed_text: None,
            });
        }
    }

    // 2. Multi-line block comments and consecutive `//` line comments (`FoldingRangeKind::Comment`).
    if let Ok(lexed) = lex(sources, source_id) {
        let mut run_start: Option<u32> = None;
        let mut run_end: Option<u32> = None;
        for lexeme in lexed.lexemes() {
            match lexeme.kind() {
                LexemeKind::Trivia(TriviaKind::BlockComment) => {
                    flush_comment_run(&mut run_start, &mut run_end, &mut seen, &mut out);
                    let range = span_range(sources, lexeme.span())?;
                    if range.end.line > range.start.line
                        && seen.insert((range.start.line, range.end.line))
                    {
                        out.push(FoldingRange {
                            start_line: range.start.line,
                            start_character: None,
                            end_line: range.end.line,
                            end_character: None,
                            kind: Some(FoldingRangeKind::Comment),
                            collapsed_text: None,
                        });
                    }
                }
                LexemeKind::Trivia(TriviaKind::LineComment) => {
                    let line = span_range(sources, lexeme.span())?.start.line;
                    let current = run_start.zip(run_end);
                    match crate::navigation_extras_kernel::step_comment_run(current, line) {
                        crate::navigation_extras_kernel::CommentRunStep::Extend { start, end } => {
                            run_start = Some(start);
                            run_end = Some(end);
                        }
                        crate::navigation_extras_kernel::CommentRunStep::FlushAndStart {
                            new_start,
                            new_end,
                            ..
                        } => {
                            flush_comment_run(&mut run_start, &mut run_end, &mut seen, &mut out);
                            run_start = Some(new_start);
                            run_end = Some(new_end);
                        }
                    }
                }
                LexemeKind::Trivia(TriviaKind::Whitespace | TriviaKind::Newline) => {}
                _ => {
                    flush_comment_run(&mut run_start, &mut run_end, &mut seen, &mut out);
                }
            }
        }
        flush_comment_run(&mut run_start, &mut run_end, &mut seen, &mut out);
    }

    // 3. Multi-line AST items, primary constructors, blocks, control expressions, and calls.
    if let Some(parsed) = parsed_file {
        for (_, node) in parsed.ast().items().iter() {
            if matches!(
                node.payload(),
                Item::Classifier(_)
                    | Item::Companion(_)
                    | Item::Function { .. }
                    | Item::Deinit { .. }
            ) {
                push_region_fold(sources, node.span(), &mut seen, &mut out)?;
            }
            if let Item::Classifier(classifier) = node.payload()
                && let Some(ctor) = &classifier.primary_constructor
                && let Some(right_paren) = ctor.right_paren_span
            {
                let start_line = span_range(sources, ctor.left_paren_span)?.start.line;
                let end_line = span_range(sources, right_paren)?.end.line;
                push_region_lines(start_line, end_line, &mut seen, &mut out);
            }
        }
        for (_, node) in parsed.ast().statements().iter() {
            if matches!(
                node.payload(),
                Statement::Block { .. }
                    | Statement::ControlBody { .. }
                    | Statement::LambdaBody { .. }
                    | Statement::While { .. }
                    | Statement::For { .. }
                    | Statement::Loop { .. }
            ) {
                push_region_fold(sources, node.span(), &mut seen, &mut out)?;
            }
        }
        for (_, node) in parsed.ast().expressions().iter() {
            match node.payload() {
                Expression::When { .. } | Expression::If { .. } => {
                    push_region_fold(sources, node.span(), &mut seen, &mut out)?;
                }
                Expression::Call { arguments, .. } if !arguments.is_empty() => {
                    push_region_fold(sources, node.span(), &mut seen, &mut out)?;
                }
                _ => {}
            }
        }
    }

    out.sort_by_key(|r| (r.start_line, r.end_line));
    Ok(out)
}

fn flush_comment_run(
    run_start: &mut Option<u32>,
    run_end: &mut Option<u32>,
    seen: &mut BTreeSet<(u32, u32)>,
    out: &mut Vec<FoldingRange>,
) {
    if let (Some(start), Some(end)) = (*run_start, *run_end)
        && end > start
        && seen.insert((start, end))
    {
        out.push(FoldingRange {
            start_line: start,
            start_character: None,
            end_line: end,
            end_character: None,
            kind: Some(FoldingRangeKind::Comment),
            collapsed_text: None,
        });
    }
    *run_start = None;
    *run_end = None;
}

fn push_region_lines(
    start_line: u32,
    end_line: u32,
    seen: &mut BTreeSet<(u32, u32)>,
    out: &mut Vec<FoldingRange>,
) {
    let Some(fold_end) =
        crate::navigation_extras_kernel::region_fold_end_line(start_line, end_line)
    else {
        return;
    };
    if seen.insert((start_line, fold_end)) {
        out.push(FoldingRange {
            start_line,
            start_character: None,
            end_line: fold_end,
            end_character: None,
            kind: Some(FoldingRangeKind::Region),
            collapsed_text: None,
        });
    }
}

fn push_region_fold(
    sources: &lang_frontend::source::SourceMap,
    span: Span,
    seen: &mut BTreeSet<(u32, u32)>,
    out: &mut Vec<FoldingRange>,
) -> Result<(), PositionMappingError> {
    let range = span_range(sources, span)?;
    push_region_lines(range.start.line, range.end.line, seen, out);
    Ok(())
}

/// 跳转到光标处符号或表达式的底层名义类型声明（`textDocument/typeDefinition`）。
pub(crate) fn type_definition<F>(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    offset: usize,
    uri_for_unit: F,
) -> Result<Option<GotoDefinitionResponse>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let Some(typed) = snapshot.typed() else {
        return Ok(None);
    };
    let names = snapshot.name_snapshot().names();
    let sources = snapshot.name_snapshot().sources();
    let parsed_file = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id);

    // 1. If cursor is already on a nominal type reference/declaration, jump directly to it.
    let entry_target = snapshot
        .definitions()
        .entry_at(source_unit, offset)
        .and_then(|(_, targets)| targets.first().copied());
    if let Some(target) = entry_target
        && let Some(decl) = names.index().declarations().iter().find(|d| {
            d.source_unit() == target.source_unit
                && d.name_span() == target.span
                && d.namespace() == Namespace::Type
        })
    {
        return decl_location_response(sources, decl, &uri_for_unit);
    }

    // 2. Prefer substituted expression type at cursor (preserves concrete generic projections like `h.value` -> `Point`,
    //    and skips unsubstituted `T` on generic callees to pick the `Call` result).
    //    When cursor is directly on the `super` keyword of `super<Iface>.member`, resolve to `Iface` instead of the member return type.
    let mut resolved_type: Option<UnitTypeId> = None;
    if let Some(parsed) = parsed_file {
        for (_, node) in parsed.ast().expressions().iter() {
            if let Expression::SuperMember { interface, .. } = node.payload() {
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
                    && let Some(iface_ty) = typed
                        .type_ref_type(UnitTypeRefId::new(source_unit, *interface))
                        .or_else(|| {
                            typed
                                .signatures()
                                .type_ref_type(UnitTypeRefId::new(source_unit, *interface))
                        })
                {
                    resolved_type = Some(iface_ty);
                    break;
                }
            }
        }
    }
    if resolved_type.is_none()
        && let Some(parsed) = parsed_file
    {
        let mut best: Option<(usize, UnitTypeId)> = None;
        for (expr_id, node) in parsed.ast().expressions().iter() {
            let s = node.span();
            if s.start() <= offset
                && offset <= s.end()
                && let Some(ty) = typed.expression_type(UnitExpressionId::new(source_unit, expr_id))
                && unwrap_nominal_declaration(ty, typed).is_some()
            {
                let len = s.len();
                if crate::navigation_extras_kernel::should_replace_innermost_expr(
                    best.map(|(best_len, _)| best_len),
                    len,
                ) {
                    best = Some((len, ty));
                }
            }
        }
        if let Some((_, ty)) = best {
            resolved_type = Some(ty);
        }
    }

    // 3. Fallback to declaration/symbol/field/callable return type.
    if resolved_type.is_none()
        && let Some(target) = entry_target
    {
        if let Some(unit_names) = names
            .source_units()
            .iter()
            .find(|u| u.source_unit() == target.source_unit)
            && let Some(sym) = unit_names
                .resolution()
                .symbols()
                .iter()
                .find(|s| s.span() == target.span)
        {
            resolved_type = typed.symbol_type(UnitSymbolId::new(target.source_unit, sym.id()));
        }
        if resolved_type.is_none()
            && let Some(decl) = names
                .index()
                .declarations()
                .iter()
                .find(|d| d.source_unit() == target.source_unit && d.name_span() == target.span)
            && let Some(callable) = typed
                .signatures()
                .declaration(decl.id())
                .and_then(|s| s.callable())
        {
            resolved_type = Some(callable.return_type());
        }
        if resolved_type.is_none() {
            'outer: for sig in typed.signatures().declarations() {
                if let Some(callable) = sig.callable()
                    && callable.name_span() == target.span
                {
                    resolved_type = Some(callable.return_type());
                    break 'outer;
                }
                if let Some(nominal) = sig.nominal() {
                    for field in nominal.fields() {
                        if field.span() == target.span {
                            resolved_type = Some(field.ty());
                            break 'outer;
                        }
                    }
                    for member in nominal.members().iter().chain(nominal.companion_members()) {
                        if member.name_span() == target.span {
                            resolved_type = Some(member.return_type());
                            break 'outer;
                        }
                    }
                }
            }
        }
    }

    let Some(ty_id) = resolved_type else {
        return Ok(None);
    };
    let Some(declaration) = unwrap_nominal_declaration(ty_id, typed) else {
        return Ok(None);
    };
    let Some(decl) = names
        .index()
        .declarations()
        .iter()
        .find(|d| d.id() == declaration)
    else {
        return Ok(None);
    };
    decl_location_response(sources, decl, &uri_for_unit)
}

fn unwrap_nominal_declaration(
    ty_id: UnitTypeId,
    typed: &lang_frontend::type_checking::CompilationUnitTypes,
) -> Option<lang_frontend::name_resolution::DeclarationId> {
    unwrap_nominal_declaration_depth(ty_id, typed, 0)
}

fn unwrap_nominal_declaration_depth(
    mut ty_id: UnitTypeId,
    typed: &lang_frontend::type_checking::CompilationUnitTypes,
    depth: usize,
) -> Option<lang_frontend::name_resolution::DeclarationId> {
    for step in depth..16 {
        match typed.types().get(ty_id)? {
            UnitTypeKind::Nullable(inner)
            | UnitTypeKind::EnumCase { root: inner, .. }
            | UnitTypeKind::StaticSelf(inner)
            | UnitTypeKind::Function {
                return_type: inner, ..
            } => ty_id = *inner,
            UnitTypeKind::Intrinsic { arguments, .. } if arguments.len() == 1 => {
                ty_id = arguments[0];
            }
            UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap,
                arguments,
            } if arguments.len() == 2 => {
                return unwrap_nominal_declaration_depth(arguments[1], typed, step + 1)
                    .or_else(|| unwrap_nominal_declaration_depth(arguments[0], typed, step + 1));
            }
            UnitTypeKind::TypeParameter(sym) => {
                let UnitTypeParameterBound::Interface(iface_ty) =
                    typed.signatures().type_parameter(*sym)?.bound()
                else {
                    return None;
                };
                ty_id = iface_ty;
            }
            UnitTypeKind::Nominal { declaration, .. } => return Some(*declaration),
            _ => return None,
        }
    }
    None
}

fn decl_location_response<F>(
    sources: &lang_frontend::source::SourceMap,
    decl: &lang_frontend::name_resolution::UnitDeclaration,
    uri_for_unit: &F,
) -> Result<Option<GotoDefinitionResponse>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let Some(uri) = uri_for_unit(decl.source_unit()) else {
        return Ok(None);
    };
    let range = span_range(sources, decl.name_span())?;
    Ok(Some(GotoDefinitionResponse::Scalar(Location::new(
        uri, range,
    ))))
}

/// 查找光标处接口或接口方法的全部具体实现（`textDocument/implementation`）。
pub(crate) fn implementations<F>(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    offset: usize,
    uri_for_unit: F,
) -> Result<Option<GotoDefinitionResponse>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let Some(typed) = snapshot.typed() else {
        return Ok(None);
    };
    let names = snapshot.name_snapshot().names();
    let sources = snapshot.name_snapshot().sources();
    let Some((_, targets)) = snapshot.definitions().entry_at(source_unit, offset) else {
        return Ok(None);
    };
    let Some(target) = targets.first().copied() else {
        return Ok(None);
    };

    // Case 1: Cursor is on an `interface` declaration/reference -> find all concrete implementing types.
    if let Some(iface_decl) = names.index().declarations().iter().find(|d| {
        d.source_unit() == target.source_unit
            && d.name_span() == target.span
            && d.namespace() == Namespace::Type
    }) && typed
        .signatures()
        .declaration(iface_decl.id())
        .and_then(|s| s.nominal())
        .is_some_and(|n| n.kind() == lang_frontend::type_checking::NominalKind::Interface)
    {
        let mut locations = Vec::new();
        for decl in names.index().declarations() {
            if decl.namespace() != Namespace::Type || decl.id() == iface_decl.id() {
                continue;
            }
            let Some(nominal) = typed
                .signatures()
                .declaration(decl.id())
                .and_then(|s| s.nominal())
            else {
                continue;
            };
            if nominal.kind() == lang_frontend::type_checking::NominalKind::Interface {
                continue;
            }
            let implements = nominal.interfaces().iter().any(|&ty| {
                matches!(
                    typed.types().get(ty),
                    Some(UnitTypeKind::Nominal { declaration, .. }) if *declaration == iface_decl.id()
                )
            });
            if implements && let Some(uri) = uri_for_unit(decl.source_unit()) {
                let range = span_range(sources, decl.name_span())?;
                locations.push(Location::new(uri, range));
            }
        }
        return finish_implementation_locations(locations);
    }

    // Case 2: Cursor is on an `interface` method OR on a concrete overriding method/call site
    // -> collect all matching interface requirements and return all sibling implementations + delegations.
    let mut matched_requirements: Vec<(
        lang_frontend::name_resolution::DeclarationId,
        &lang_frontend::type_checking::UnitNominalSignature,
        &lang_frontend::type_checking::UnitCallableSignature,
    )> = Vec::new();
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
        let Some(member) = nominal
            .members()
            .iter()
            .find(|m| m.name_span() == target.span)
        else {
            continue;
        };
        if nominal.kind() == lang_frontend::type_checking::NominalKind::Interface {
            matched_requirements.push((decl.id(), nominal, member));
        } else {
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
                    {
                        matched_requirements.push((*iface_id, iface_nominal, iface_member));
                    }
                }
            }
        }
        break;
    }
    if !matched_requirements.is_empty() {
        let mut locations = Vec::new();
        for (iface_id, iface_nominal, iface_member) in matched_requirements {
            collect_interface_method_implementations(
                snapshot,
                typed,
                iface_id,
                iface_nominal,
                iface_member,
                &uri_for_unit,
                &mut locations,
            )?;
        }
        return finish_implementation_locations(locations);
    }

    Ok(None)
}

fn collect_interface_method_implementations<F>(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    iface_id: lang_frontend::name_resolution::DeclarationId,
    iface_nominal: &lang_frontend::type_checking::UnitNominalSignature,
    iface_member: &lang_frontend::type_checking::UnitCallableSignature,
    uri_for_unit: &F,
    locations: &mut Vec<Location>,
) -> Result<(), PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let names = snapshot.name_snapshot().names();
    let sources = snapshot.name_snapshot().sources();
    let parsed_files = snapshot.name_snapshot().parsed_files();
    for decl in names.index().declarations() {
        if decl.namespace() != Namespace::Type || decl.id() == iface_id {
            continue;
        }
        let Some(nominal) = typed
            .signatures()
            .declaration(decl.id())
            .and_then(|s| s.nominal())
        else {
            continue;
        };
        let is_sub_interface =
            nominal.kind() == lang_frontend::type_checking::NominalKind::Interface;
        let iface_args = nominal
            .interfaces()
            .iter()
            .find_map(|&ty| match typed.types().get(ty) {
                Some(UnitTypeKind::Nominal {
                    declaration,
                    arguments,
                }) if *declaration == iface_id => Some(arguments.as_slice()),
                _ => None,
            });
        let Some(iface_args) = iface_args else {
            continue;
        };
        let iface_subst = [crate::ide_features::nominal_type_substitutions(
            iface_nominal,
            iface_args,
        )];
        let expected_key =
            crate::signature_help::callable_signature_key(iface_member, typed, names, &iface_subst);
        for member in nominal.members() {
            if member.name() == iface_member.name()
                && (!is_sub_interface
                    || !crate::scope_query::is_abstract_interface_method(
                        parsed_files,
                        member.name_span(),
                    ))
                && crate::signature_help::callable_signature_key(member, typed, names, &[])
                    == expected_key
                && let Some(uri) = uri_for_unit(decl.source_unit())
            {
                let range = span_range(sources, member.name_span())?;
                locations.push(Location::new(uri, range));
            }
        }
        if !is_sub_interface {
            for plan in typed.signatures().delegations() {
                if plan.owner() == decl.id()
                    && plan
                        .forwarders()
                        .iter()
                        .any(|f| f.requirement() == iface_member.target())
                    && let Some(uri) = uri_for_unit(decl.source_unit())
                {
                    let range = span_range(sources, plan.delegation_span())?;
                    locations.push(Location::new(uri, range));
                }
            }
        }
    }
    Ok(())
}

fn finish_implementation_locations(
    mut locations: Vec<Location>,
) -> Result<Option<GotoDefinitionResponse>, PositionMappingError> {
    if locations.is_empty() {
        return Ok(None);
    }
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
    Ok(Some(GotoDefinitionResponse::Array(locations)))
}
