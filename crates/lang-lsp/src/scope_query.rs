//! 补全与签名帮助共享的作用域查询、表达式定位与内存错误恢复工具。

use std::collections::BTreeSet;

use lang_frontend::{
    analysis::{DISPLAY_PATH, UnitSourceDescriptor, analyze_unit_names, append_builtin_display},
    lexer::{Keyword, Lexeme, LexemeKind, Symbol, TokenKind, lex},
    name_resolution::{
        CompilationUnitNames, DeclarationVisibility, Namespace, SourceUnitId, SourceUnitKey,
        SymbolKind as FrontSymbolKind, UnitDeclaration, UnitReferenceTarget,
    },
    parser::{
        BinaryOperator, Expression, ForBinding, Item, LiteralKind, NameMarker, ParsedFile,
        Statement,
    },
    source::{SourceId, SourceMap},
    type_checking::{
        CompilationUnitTypes, IntrinsicTypeConstructor, NominalKind, UnitExpressionId,
        UnitNominalSignature, UnitTypeId, UnitTypeKind, check_compilation_unit_types,
        standard_environments,
    },
};

use crate::unit_analysis_snapshot::UnitAnalysisSnapshot;

/// 在内存中替换目标源码文本并重建带嵌入式 `Display` 授权的编译单元快照。
pub(crate) fn recover_unit_snapshot(
    snapshot: &UnitAnalysisSnapshot,
    target_unit: SourceUnitId,
    target_source_id: SourceId,
    repaired_text: String,
) -> Option<(UnitAnalysisSnapshot, SourceUnitId, SourceId)> {
    let orig_sources = snapshot.name_snapshot().sources();
    let orig_units = snapshot.name_snapshot().names().index().source_units();
    let mut new_sources = SourceMap::new();
    let mut descriptors = Vec::with_capacity(orig_units.len());
    let mut new_target_sid = None;

    for su in orig_units {
        let sid = su.source_id();
        let name = orig_sources.source_name(sid).ok()?;
        // Skip the previously appended embedded Display source; we re-append it via
        // `append_builtin_display` so the new `NameEnvironment` authorizes its exact `SourceId`.
        if su
            .key()
            .logical_path()
            .is_some_and(|p| p.as_str() == DISPLAY_PATH)
            && name.starts_with("koven-std/")
        {
            continue;
        }
        let orig_text = orig_sources.source_text(sid).ok()?;
        let text = if su.id() == target_unit && sid == target_source_id {
            repaired_text.clone()
        } else {
            orig_text.to_owned()
        };
        let new_sid = new_sources.add_source(name, text).ok()?;
        if su.id() == target_unit {
            new_target_sid = Some(new_sid);
        }
        let desc = match su.key() {
            SourceUnitKey::Rooted { root, logical_path } => {
                UnitSourceDescriptor::new(root.as_str(), logical_path.as_str(), new_sid)
            }
            SourceUnitKey::MemoryDocument => UnitSourceDescriptor::memory_document(new_sid),
        };
        descriptors.push(desc);
    }

    let (mut name_env, type_env) = standard_environments();
    append_builtin_display(
        &mut new_sources,
        &mut descriptors,
        &mut name_env,
        "koven-std",
    )
    .ok()?;
    let name_snapshot = analyze_unit_names(new_sources, descriptors, name_env).ok()?;
    let validated = name_snapshot.validated_names()?;
    let inputs = name_snapshot.inputs();
    let typed =
        check_compilation_unit_types(name_snapshot.sources(), &inputs, validated, &type_env)
            .ok()?;
    let new_sid = new_target_sid?;
    let new_su = name_snapshot
        .names()
        .index()
        .source_units()
        .iter()
        .find(|u| u.source_id() == new_sid)?
        .id();
    let recovered =
        UnitAnalysisSnapshot::finish(name_snapshot, Some(typed), None, Vec::new()).ok()?;
    Some((recovered, new_su, new_sid))
}

/// 将 `orig_text[start..end]` 替换为等长空格（保留换行，维持其余源码偏移不变）。
pub(crate) fn replace_span_with_spaces(
    orig_text: &str,
    start: usize,
    end: usize,
) -> Option<String> {
    if !crate::scope_query_kernel::replace_span_bounds_valid(start, end, orig_text.len()) {
        return None;
    }
    let mut out = String::with_capacity(orig_text.len());
    out.push_str(&orig_text[..start]);
    for ch in orig_text[start..end].chars() {
        out.push(if ch == '\n' { '\n' } else { ' ' });
    }
    out.push_str(&orig_text[end..]);
    Some(out)
}

/// 将 `orig_text[start..end]` 替换为以 `0` 开头的等长空白占位（保留换行）。
pub(crate) fn replace_span_with_zero(orig_text: &str, start: usize, end: usize) -> Option<String> {
    if !crate::scope_query_kernel::replace_span_bounds_valid(start, end, orig_text.len()) {
        return None;
    }
    let mut out = String::with_capacity(orig_text.len());
    out.push_str(&orig_text[..start]);
    let mut wrote_zero = false;
    for ch in orig_text[start..end].chars() {
        if ch == '\n' {
            out.push('\n');
        } else if !wrote_zero {
            out.push('0');
            wrote_zero = true;
        } else {
            out.push(' ');
        }
    }
    out.push_str(&orig_text[end..]);
    Some(out)
}

/// 从后向前定位完整后缀接收者表达式的起点字节偏移（支持 `a.b.c`、`factory()`、`arr[0]`、`f<T>()`）。
pub(crate) fn find_receiver_expression_start(receiver_tokens: &[Lexeme]) -> Option<usize> {
    if receiver_tokens.is_empty() {
        return None;
    }
    let mut idx = receiver_tokens.len();
    let mut start = receiver_tokens.last()?.span().start();
    loop {
        if idx == 0 {
            break;
        }
        let tok = receiver_tokens[idx - 1];
        match tok.kind() {
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) => {
                let open = match_open_delim_backwards(
                    receiver_tokens,
                    idx - 1,
                    Symbol::LeftParen,
                    Symbol::RightParen,
                )?;
                start = receiver_tokens[open].span().start();
                idx = open;
                // Check for optional `<...>` type arguments immediately before `(`.
                if idx > 0
                    && matches!(
                        receiver_tokens[idx - 1].kind(),
                        LexemeKind::Token(TokenKind::Symbol(Symbol::Greater))
                    )
                    && let Some(lt) = skip_angle_brackets_backwards(receiver_tokens, idx - 1)
                {
                    start = receiver_tokens[lt].span().start();
                    idx = lt;
                }
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBracket)) => {
                let open = match_open_delim_backwards(
                    receiver_tokens,
                    idx - 1,
                    Symbol::LeftBracket,
                    Symbol::RightBracket,
                )?;
                start = receiver_tokens[open].span().start();
                idx = open;
            }
            LexemeKind::Token(
                TokenKind::Identifier | TokenKind::Keyword(Keyword::This | Keyword::Super),
            ) => {
                start = tok.span().start();
                idx -= 1;
                if idx > 0
                    && matches!(
                        receiver_tokens[idx - 1].kind(),
                        LexemeKind::Token(TokenKind::Symbol(Symbol::Dot | Symbol::QuestionDot))
                    )
                {
                    idx -= 1;
                } else {
                    break;
                }
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::BangBang | Symbol::Question)) => {
                start = tok.span().start();
                idx -= 1;
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)) => {
                if let Some((super_idx, _)) =
                    skip_super_angle_brackets_backwards(receiver_tokens, idx - 1)
                {
                    start = receiver_tokens[super_idx].span().start();
                }
                break;
            }
            _ => break,
        }
    }
    Some(start)
}

fn skip_super_angle_brackets_backwards(tokens: &[Lexeme], gt_idx: usize) -> Option<(usize, usize)> {
    if !matches!(
        tokens.get(gt_idx).map(|t| t.kind()),
        Some(LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)))
    ) {
        return None;
    }
    let mut depth = 1usize;
    let mut i = gt_idx;
    while i > 0 && depth > 0 {
        i -= 1;
        let step_tok = crate::scope_query_kernel::classify_angle_scan_token(tokens[i].kind());
        depth = crate::scope_query_kernel::step_angle_brackets_backwards(depth, step_tok)?;
    }
    if depth != 0 || i == 0 {
        return None;
    }
    matches!(
        tokens[i - 1].kind(),
        LexemeKind::Token(TokenKind::Keyword(Keyword::Super))
    )
    .then_some((i - 1, i))
}

fn unwrap_modified_item<'a>(parsed: &'a ParsedFile, payload: &'a Item) -> Option<&'a Item> {
    match payload {
        Item::Modified { declaration, .. } => parsed
            .ast()
            .items()
            .get(*declaration)
            .ok()
            .map(|n| n.payload()),
        other => Some(other),
    }
}

fn decl_matches_package(
    names: &CompilationUnitNames,
    decl: &UnitDeclaration,
    pkg_segs: &[&str],
) -> bool {
    names
        .index()
        .packages()
        .get(decl.package().index())
        .and_then(|p| p.name())
        .is_some_and(|p| {
            if pkg_segs.is_empty() {
                p.is_default()
            } else {
                p.segments().len() == pkg_segs.len()
                    && p.segments()
                        .iter()
                        .zip(pkg_segs.iter())
                        .all(|(a, b)| a == b)
            }
        })
}

/// 判断接口方法声明在 AST 中是否无默认方法体（即抽象方法）。
pub(crate) fn is_abstract_interface_method(
    parsed_files: &[ParsedFile],
    method_name_span: lang_frontend::source::Span,
) -> bool {
    let Some(parsed) = parsed_files
        .iter()
        .find(|p| p.source_id() == method_name_span.source_id())
    else {
        return true;
    };
    for (_, node) in parsed.ast().items().iter() {
        if let Some(Item::Function {
            name: NameMarker::Present(s),
            form,
            ..
        }) = unwrap_modified_item(parsed, node.payload())
            && *s == method_name_span
        {
            return matches!(
                form,
                lang_frontend::parser::FunctionForm::ImplicitUnitAbsent
                    | lang_frontend::parser::FunctionForm::Explicit {
                        body: lang_frontend::parser::FunctionBody::Absent,
                        ..
                    }
            );
        }
    }
    true
}

/// 返回在 `offset` 处拥有有效实例接收者（排除顶层与 `companion` 块）的最内层名义类型声明。
pub(crate) fn enclosing_instance_nominal_decl<'a>(
    names: &'a CompilationUnitNames,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    offset: usize,
) -> Option<&'a UnitDeclaration> {
    let decl = names
        .index()
        .declarations()
        .iter()
        .filter(|decl| decl.namespace() == Namespace::Type && decl.source_unit() == source_unit)
        .filter_map(|decl| {
            let item = parsed.ast().items().get(decl.root()).ok()?;
            let span = item.span();
            (span.start() <= offset && offset <= span.end()).then_some((span.len(), decl))
        })
        .min_by_key(|(len, _)| *len)
        .map(|(_, decl)| decl)?;
    let root_node = parsed.ast().items().get(decl.root()).ok()?;
    if let Some(Item::Classifier(classifier)) = unwrap_modified_item(parsed, root_node.payload())
        && let Some(body) = &classifier.body
    {
        for &member_id in &body.members {
            let Ok(member_node) = parsed.ast().items().get(member_id) else {
                continue;
            };
            if matches!(
                unwrap_modified_item(parsed, member_node.payload()),
                Some(Item::Companion(_))
            ) && member_node.span().start() <= offset
                && offset <= member_node.span().end()
            {
                return None;
            }
        }
    }
    Some(decl)
}

/// 解析限定 `super<Interface>` 接收者（验证当前位置拥有实例接收者且外层类型实现了目标接口，并提取替换后的接口类型实参）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_super_interface<'a>(
    names: &'a CompilationUnitNames,
    typed: &'a CompilationUnitTypes,
    _parsed_files: &[ParsedFile],
    parsed_file: Option<&ParsedFile>,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    cursor_offset: usize,
    text: &str,
    receiver_tokens: &[Lexeme],
) -> Option<(
    &'a UnitDeclaration,
    &'a UnitNominalSignature,
    Vec<UnitTypeId>,
)> {
    let gt_idx = receiver_tokens.len().checked_sub(1)?;
    let (_, lt_idx) = skip_super_angle_brackets_backwards(receiver_tokens, gt_idx)?;
    let mut segs = Vec::new();
    let mut expect_ident = true;
    for tok in &receiver_tokens[lt_idx + 1..gt_idx] {
        if expect_ident {
            if matches!(tok.kind(), LexemeKind::Token(TokenKind::Identifier)) {
                segs.push(&text[tok.span().start()..tok.span().end()]);
                expect_ident = false;
            } else {
                break;
            }
        } else if matches!(
            tok.kind(),
            LexemeKind::Token(TokenKind::Symbol(Symbol::Dot))
        ) {
            expect_ident = true;
        } else {
            break;
        }
    }
    if segs.is_empty() {
        return None;
    }
    let parsed = parsed_file?;
    let enclosing_decl =
        enclosing_instance_nominal_decl(names, parsed, source_unit, cursor_offset)?;
    let enclosing = typed
        .signatures()
        .declaration(enclosing_decl.id())?
        .nominal()?;
    let iface_decl = if segs.len() == 1 {
        visible_declarations(names, parsed_file, sources, source_unit)
            .into_iter()
            .find_map(|(visible_name, decl)| {
                (visible_name == segs[0] && decl.namespace() == Namespace::Type).then_some(decl)
            })?
    } else {
        let (pkg_segs, type_name) = (&segs[..segs.len() - 1], segs[segs.len() - 1]);
        names.index().declarations().iter().find(|decl| {
            decl.namespace() == Namespace::Type
                && decl.name() == type_name
                && (decl.source_unit() == source_unit
                    || matches!(
                        decl.visibility(),
                        DeclarationVisibility::Public | DeclarationVisibility::Internal
                    ))
                && decl_matches_package(names, decl, pkg_segs)
        })?
    };
    let iface_nominal = typed.signatures().declaration(iface_decl.id())?.nominal()?;
    if iface_nominal.kind() != NominalKind::Interface {
        return None;
    }
    let iface_args = enclosing
        .interfaces()
        .iter()
        .find_map(|&ty| match typed.types().get(ty) {
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) if *declaration == iface_decl.id() => Some(arguments.clone()),
            _ => None,
        })?;
    Some((iface_decl, iface_nominal, iface_args))
}

fn match_open_delim_backwards(
    tokens: &[Lexeme],
    close_idx: usize,
    open_sym: Symbol,
    close_sym: Symbol,
) -> Option<usize> {
    let mut depth = 1usize;
    let mut i = close_idx;
    while i > 0 && depth > 0 {
        i -= 1;
        match tokens[i].kind() {
            LexemeKind::Token(TokenKind::Symbol(sym)) if sym == close_sym => depth += 1,
            LexemeKind::Token(TokenKind::Symbol(sym)) if sym == open_sym => depth -= 1,
            _ => {}
        }
    }
    (depth == 0).then_some(i)
}

/// 若 `gt_idx` 处的 `>` 闭合了一个合法泛型实参列表 `<...>`，返回对应 `<` 的索引；否则返回 `None`。
pub(crate) fn skip_angle_brackets_backwards(tokens: &[Lexeme], gt_idx: usize) -> Option<usize> {
    if !matches!(
        tokens.get(gt_idx).map(|t| t.kind()),
        Some(LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)))
    ) {
        return None;
    }
    let mut depth = 1usize;
    let mut i = gt_idx;
    while i > 0 && depth > 0 {
        i -= 1;
        let step_tok = crate::scope_query_kernel::classify_angle_scan_token(tokens[i].kind());
        depth = crate::scope_query_kernel::step_angle_brackets_backwards(depth, step_tok)?;
    }
    if depth != 0 || i == 0 {
        return None;
    }
    // Generic arguments must immediately follow an identifier callee/type name, and must not
    // look like spaced comparison operators (`a < b, c > (d)`).
    let before_lt = tokens[i - 1];
    if !matches!(before_lt.kind(), LexemeKind::Token(TokenKind::Identifier)) {
        return None;
    }
    let adjacent_to_callee = before_lt.span().end() == tokens[i].span().start();
    let adjacent_to_paren = tokens
        .get(gt_idx + 1)
        .is_some_and(|next| tokens[gt_idx].span().end() == next.span().start());
    (adjacent_to_callee || adjacent_to_paren).then_some(i)
}

/// 判断光标偏移是否位于给定名义类型声明的 AST 范围内（用于 private 成员可见性检查）。
pub(crate) fn is_inside_nominal_decl(
    parsed_files: &[ParsedFile],
    decl: &UnitDeclaration,
    caller_unit: SourceUnitId,
    cursor_offset: usize,
) -> bool {
    if caller_unit != decl.source_unit() {
        return false;
    }
    parsed_files
        .iter()
        .find(|p| p.source_id() == decl.name_span().source_id())
        .and_then(|p| p.ast().items().get(decl.root()).ok())
        .is_some_and(|item| {
            let span = item.span();
            crate::scope_query_kernel::span_contains_offset(span.start(), span.end(), cursor_offset)
        })
}

/// 查找在 `recv_end` 结束（且优先匹配 `expr_start`）的 AST 表达式并读取其推导类型。
pub(crate) fn expression_type_ending_at(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_file: Option<&ParsedFile>,
    source_unit: SourceUnitId,
    expr_start: Option<usize>,
    recv_end: usize,
) -> Option<UnitTypeId> {
    let parsed = parsed_file?;
    let mut best: Option<(bool, usize, UnitTypeId)> = None;
    for (expr_id, node) in parsed.ast().expressions().iter() {
        let span = node.span();
        if span.end() != recv_end {
            continue;
        }
        let Some(ty) =
            recover_expression_type_ignoring_error(typed, names, parsed, source_unit, expr_id, 0)
        else {
            continue;
        };
        let exact_start = expr_start == Some(span.start());
        let len = span.len();
        let replace = crate::scope_query_kernel::should_replace_best_expr(
            best.map(|(best_exact, best_len, _)| (best_exact, best_len)),
            exact_start,
            len,
        );
        if replace {
            best = Some((exact_start, len, ty));
        }
    }
    best.map(|(_, _, ty)| ty)
}

fn recover_expression_type_ignoring_error(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    expr_id: lang_frontend::ast::ExpressionId,
    depth: usize,
) -> Option<UnitTypeId> {
    if depth > 8 {
        return None;
    }
    let key = UnitExpressionId::new(source_unit, expr_id);
    if let Some(ty) = typed.expression_type(key)
        && !matches!(typed.types().get(ty), Some(UnitTypeKind::Error))
    {
        return Some(ty);
    }
    let node = parsed.ast().expressions().get(expr_id).ok()?;
    match node.payload() {
        Expression::Group { expression } => recover_expression_type_ignoring_error(
            typed,
            names,
            parsed,
            source_unit,
            *expression,
            depth + 1,
        ),
        Expression::NonNullAssert { operand, .. } => recover_expression_type_ignoring_error(
            typed,
            names,
            parsed,
            source_unit,
            *operand,
            depth + 1,
        ),
        Expression::This => {
            enclosing_instance_nominal_decl(names, parsed, source_unit, node.span().start())
                .and_then(|decl| {
                    typed
                        .signatures()
                        .declaration(decl.id())
                        .map(|sig| sig.ty())
                })
        }
        Expression::Name => names
            .references()
            .iter()
            .find(|r| r.source_unit() == source_unit && r.span() == node.span())
            .and_then(|r| match r.target() {
                UnitReferenceTarget::Symbol(sym) => typed.symbol_type(*sym),
                UnitReferenceTarget::Declaration(decl) => typed
                    .signatures()
                    .declaration(*decl)
                    .and_then(|sig| typed.symbol_type(sig.symbol()).or(Some(sig.ty()))),
                _ => None,
            }),
        Expression::Call { callee, .. } => {
            if let Some(call) = typed.calls().iter().find(|c| c.expression() == key)
                && let Some(callable) =
                    crate::definition::callable_signature_for_target(typed, call.target())
            {
                return Some(callable.return_type());
            }
            if let Some(ctor) = typed.constructions().iter().find(|c| c.expression() == key) {
                return Some(ctor.result_type());
            }
            let callee_node = parsed.ast().expressions().get(*callee).ok()?;
            let callee_span = match callee_node.payload() {
                Expression::Name => callee_node.span(),
                Expression::Member { name_span, .. } => *name_span,
                _ => return None,
            };
            names
                .references()
                .iter()
                .filter(|r| r.source_unit() == source_unit && r.span() == callee_span)
                .find_map(|r| match r.target() {
                    UnitReferenceTarget::Declaration(decl) => {
                        let sig = typed.signatures().declaration(*decl)?;
                        if let Some(callable) = sig.callable() {
                            Some(callable.return_type())
                        } else if sig.nominal().is_some() {
                            Some(sig.ty())
                        } else {
                            None
                        }
                    }
                    UnitReferenceTarget::Symbol(sym) => {
                        match typed.types().get(typed.symbol_type(*sym)?) {
                            Some(UnitTypeKind::Function { return_type, .. }) => Some(*return_type),
                            Some(UnitTypeKind::EnumCase { root, .. }) => Some(*root),
                            _ => None,
                        }
                    }
                    _ => None,
                })
        }
        Expression::Member { .. } => typed
            .aggregate_projections()
            .iter()
            .find(|p| p.expression() == key)
            .and_then(|p| typed.symbol_type(p.field()))
            .or_else(|| typed.safe_member(key).map(|s| s.result_type())),
        Expression::Index { receiver, .. } => {
            let mut cur = recover_expression_type_ignoring_error(
                typed,
                names,
                parsed,
                source_unit,
                *receiver,
                depth + 1,
            )?;
            for _ in 0..8 {
                match typed.types().get(cur) {
                    Some(UnitTypeKind::Nullable(inner) | UnitTypeKind::StaticSelf(inner)) => {
                        cur = *inner;
                    }
                    _ => break,
                }
            }
            match typed.types().get(cur) {
                Some(UnitTypeKind::Intrinsic {
                    constructor:
                        IntrinsicTypeConstructor::Array
                        | IntrinsicTypeConstructor::List
                        | IntrinsicTypeConstructor::MutableList
                        | IntrinsicTypeConstructor::View,
                    arguments,
                }) => arguments.first().copied(),
                Some(UnitTypeKind::Intrinsic {
                    constructor:
                        IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap,
                    arguments,
                }) => arguments.get(1).copied(),
                _ => None,
            }
        }
        Expression::Binary {
            operator: BinaryOperator::Elvis,
            left,
            right,
            ..
        } => {
            let left_is_null = parsed
                .ast()
                .expressions()
                .get(*left)
                .ok()
                .is_some_and(|n| matches!(n.payload(), Expression::Literal(LiteralKind::Null)));
            if !left_is_null
                && let Some(left_ty) = recover_expression_type_ignoring_error(
                    typed,
                    names,
                    parsed,
                    source_unit,
                    *left,
                    depth + 1,
                )
            {
                match typed.types().get(left_ty) {
                    Some(UnitTypeKind::Nullable(inner)) => Some(*inner),
                    _ => Some(left_ty),
                }
            } else {
                recover_expression_type_ignoring_error(
                    typed,
                    names,
                    parsed,
                    source_unit,
                    *right,
                    depth + 1,
                )
            }
        }
        _ => None,
    }
}

/// 返回在 `offset` 处可见的局部符号列表（由内向外排列，排除已退出块、兄弟函数以及当前正在初始化的自身声明）。
pub(crate) fn local_symbols_in_scope<'a>(
    names: &'a CompilationUnitNames,
    parsed_file: Option<&ParsedFile>,
    source_unit: SourceUnitId,
    source_id: SourceId,
    offset: usize,
) -> Vec<(
    lang_frontend::name_resolution::SymbolId,
    &'a lang_frontend::name_resolution::Symbol,
)> {
    let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    else {
        return Vec::new();
    };
    let resolution = unit_names.resolution();
    let scopes = resolution.scopes();
    let enclosing = scopes
        .iter()
        .filter_map(|scope| {
            let span = scope.span()?;
            (span.source_id() == source_id && span.start() <= offset && offset <= span.end())
                .then_some((scope.id(), span.len()))
        })
        .min_by_key(|(_, len)| *len)
        .map(|(id, _)| id);

    let mut scope_chain = Vec::new();
    let mut current = enclosing;
    while let Some(sid) = current {
        scope_chain.push(sid);
        current = scopes
            .iter()
            .find(|s| s.id() == sid)
            .and_then(|s| s.parent());
    }

    let mut out = Vec::new();
    for sid in scope_chain {
        for sym in resolution.symbols() {
            if (sym.is_synthetic() && sym.kind() != FrontSymbolKind::LambdaParameter)
                || sym.span().source_id() != source_id
            {
                continue;
            }
            if sym.scope() != sid || sym.span().start() >= offset {
                continue;
            }
            if !crate::scope_query_kernel::is_visible_local_symbol_kind(sym.kind()) {
                continue;
            }
            if matches!(
                sym.kind(),
                FrontSymbolKind::Variable
                    | FrontSymbolKind::Constant
                    | FrontSymbolKind::DestructuringBinding
                    | FrontSymbolKind::ForBinding
            ) && is_offset_inside_own_initializer(parsed_file, sym.span(), offset)
            {
                continue;
            }
            out.push((sym.id(), sym));
        }
    }
    out
}

fn is_offset_inside_own_initializer(
    parsed_file: Option<&ParsedFile>,
    name_span: lang_frontend::source::Span,
    offset: usize,
) -> bool {
    let Some(parsed) = parsed_file else {
        return false;
    };
    for (_, node) in parsed.ast().items().iter() {
        let decl_name = match node.payload() {
            Item::Variable { name, .. } | Item::Constant { name, .. } => name,
            _ => continue,
        };
        if matches!(decl_name, NameMarker::Present(s) if *s == name_span) {
            return offset <= node.span().end();
        }
    }
    for (_, stmt) in parsed.ast().statements().iter() {
        match stmt.payload() {
            Statement::LocalDestructuring { bindings, .. }
                if bindings
                    .iter()
                    .any(|b| matches!(b, NameMarker::Present(s) if *s == name_span)) =>
            {
                return offset <= stmt.span().end();
            }
            Statement::For { binding, body, .. } => {
                let matches_binding = match binding {
                    ForBinding::Name(m) => matches!(m, NameMarker::Present(s) if *s == name_span),
                    ForBinding::Destructuring { names, .. } => names
                        .iter()
                        .any(|m| matches!(m, NameMarker::Present(s) if *s == name_span)),
                };
                if matches_binding {
                    return parsed
                        .ast()
                        .statements()
                        .get(*body)
                        .ok()
                        .is_none_or(|b| offset < b.span().start());
                }
            }
            _ => {}
        }
    }
    false
}

pub(crate) fn find_local_symbol_in_scope<'a>(
    names: &'a CompilationUnitNames,
    parsed_file: Option<&ParsedFile>,
    source_unit: SourceUnitId,
    source_id: SourceId,
    offset: usize,
    name: &str,
) -> Option<(
    lang_frontend::name_resolution::SymbolId,
    &'a lang_frontend::name_resolution::Symbol,
)> {
    local_symbols_in_scope(names, parsed_file, source_unit, source_id, offset)
        .into_iter()
        .find(|(_, sym)| sym.name() == name)
}

/// 计算当前文件内裸名可见的全部顶层声明（同文件全部声明、同包非 private 声明、单段/多段显式导入、别名与通配导入）。
pub(crate) fn visible_declarations<'a>(
    names: &'a CompilationUnitNames,
    parsed_file: Option<&ParsedFile>,
    sources: &SourceMap,
    source_unit: SourceUnitId,
) -> Vec<(String, &'a UnitDeclaration)> {
    let current_pkg = names
        .index()
        .source_units()
        .iter()
        .find(|u| u.id() == source_unit)
        .map(|u| u.package());
    let mut out = Vec::new();

    // 1. Same file (including private) & same package (Public/Internal only).
    let ns_key = |ns: Namespace| matches!(ns, Namespace::Type);
    let mut shadowed_by_explicit: BTreeSet<(bool, String)> = BTreeSet::new();
    for decl in names.index().declarations() {
        let same_file = decl.source_unit() == source_unit;
        let same_pkg = Some(decl.package()) == current_pkg;
        if same_file
            || (same_pkg
                && matches!(
                    decl.visibility(),
                    DeclarationVisibility::Public | DeclarationVisibility::Internal
                ))
        {
            shadowed_by_explicit.insert((ns_key(decl.namespace()), decl.name().to_owned()));
            out.push((decl.name().to_owned(), decl));
        }
    }

    // 2. Explicit imports and aliases first (they take precedence over wildcard imports).
    if let Some(parsed) = parsed_file
        && let Ok(text) = sources.source_text(parsed.source_id())
    {
        let mut wildcard_pkgs: Vec<Vec<&str>> = Vec::new();
        for import in parsed.imports() {
            let segs: Vec<&str> = import
                .segments
                .iter()
                .filter_map(|s| {
                    (s.span.start() <= s.span.end() && s.span.end() <= text.len())
                        .then_some(&text[s.span.start()..s.span.end()])
                })
                .collect();
            if segs.is_empty() {
                continue;
            }
            if import.wildcard_span.is_some() {
                wildcard_pkgs.push(segs);
                continue;
            }
            let (pkg_segs, target_name) = (&segs[..segs.len() - 1], segs[segs.len() - 1]);
            let alias_name = import.alias.and_then(|a| {
                (!a.name_span.is_empty() && a.name_span.end() <= text.len())
                    .then_some(&text[a.name_span.start()..a.name_span.end()])
            });
            let exposed_name = alias_name.unwrap_or(target_name);
            for decl in names.index().declarations() {
                if decl_matches_package(names, decl, pkg_segs)
                    && decl.name() == target_name
                    && matches!(
                        decl.visibility(),
                        DeclarationVisibility::Public | DeclarationVisibility::Internal
                    )
                {
                    shadowed_by_explicit
                        .insert((ns_key(decl.namespace()), exposed_name.to_owned()));
                    out.push((exposed_name.to_owned(), decl));
                }
            }
        }

        // 3. Wildcard imports: skip names already bound in the same namespace by same-file
        // declarations, same-package declarations, or explicit imports.
        for segs in wildcard_pkgs {
            for decl in names.index().declarations() {
                if shadowed_by_explicit
                    .contains(&(ns_key(decl.namespace()), decl.name().to_owned()))
                {
                    continue;
                }
                if decl_matches_package(names, decl, &segs)
                    && matches!(
                        decl.visibility(),
                        DeclarationVisibility::Public | DeclarationVisibility::Internal
                    )
                {
                    out.push((decl.name().to_owned(), decl));
                }
            }
        }
    }

    out
}

pub(crate) fn collect_qualifier_segments<'a>(
    text: &'a str,
    receiver_tokens: &[Lexeme],
) -> Vec<&'a str> {
    let mut segs = Vec::new();
    let mut expect_ident = true;
    for tok in receiver_tokens.iter().rev() {
        if expect_ident {
            if matches!(tok.kind(), LexemeKind::Token(TokenKind::Identifier)) {
                segs.push(&text[tok.span().start()..tok.span().end()]);
                expect_ident = false;
            } else {
                break;
            }
        } else if matches!(
            tok.kind(),
            LexemeKind::Token(TokenKind::Symbol(Symbol::Dot))
        ) {
            expect_ident = true;
        } else {
            break;
        }
    }
    segs.reverse();
    segs
}

pub(crate) fn non_trivia_tokens_through(
    sources: &SourceMap,
    source_id: SourceId,
    offset: usize,
) -> Vec<Lexeme> {
    let Ok(lexed) = lex(sources, source_id) else {
        return Vec::new();
    };
    lexed
        .lexemes()
        .iter()
        .copied()
        .filter(|l| {
            !matches!(l.kind(), LexemeKind::Trivia(_) | LexemeKind::Eof)
                && l.span().start() < offset
        })
        .collect()
}
