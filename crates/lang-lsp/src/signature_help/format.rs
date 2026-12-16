//! `SignatureEntry` 构造与签名格式化辅助（独立拆分以保持 `signature_help.rs` 精简）。

use std::collections::BTreeMap;

use lang_frontend::{
    lexer::{Lexeme, LexemeKind, Symbol, TokenKind},
    name_resolution::{
        CompilationUnitNames, DeclarationId, SourceUnitId, UnitDeclaration, UnitSymbolId,
    },
    parser::ParsedFile,
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, CompilationUnitTypes, NominalKind, ParameterMode,
        UnitCallableSignature, UnitDeclarationSignature, UnitFieldSignature, UnitNominalSignature,
        UnitTypeId, UnitTypeKind,
    },
};
use lsp_types::{ParameterInformation, ParameterLabel, SignatureInformation};

use crate::ide_features::{
    format_unit_type_with_substitutions, format_unit_type_with_text_substitutions,
};

pub(super) struct SignatureEntry {
    pub(super) info: SignatureInformation,
    pub(super) param_names: Vec<String>,
    pub(super) doc_target: Option<lang_frontend::source::Span>,
}

pub(super) fn fields_constructor_signature_entry_with_substitutions(
    name: &str,
    fields: &[UnitFieldSignature],
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    substitutions: &[BTreeMap<UnitSymbolId, UnitTypeId>],
    text_substitutions: &BTreeMap<UnitSymbolId, String>,
) -> SignatureEntry {
    let mut params = Vec::with_capacity(fields.len());
    let mut param_labels = Vec::with_capacity(fields.len());
    let mut param_names = Vec::with_capacity(fields.len());
    for field in fields {
        let ty = if text_substitutions.is_empty() {
            format_unit_type_with_substitutions(field.ty(), typed, names, substitutions)
        } else {
            format_unit_type_with_text_substitutions(
                field.ty(),
                typed,
                names,
                substitutions,
                text_substitutions,
            )
        }
        .unwrap_or_else(|| "?".to_owned());
        let label = format!("{}: {ty}", field.name());
        param_names.push(field.name().to_owned());
        param_labels.push(label.clone());
        params.push(ParameterInformation {
            label: ParameterLabel::Simple(label),
            documentation: None,
        });
    }
    SignatureEntry {
        info: SignatureInformation {
            label: format!("{name}({})", param_labels.join(", ")),
            documentation: None,
            parameters: Some(params),
            active_parameter: None,
        },
        param_names,
        doc_target: None,
    }
}

pub(super) fn callable_signature_entry(
    callable: &UnitCallableSignature,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
) -> SignatureEntry {
    callable_signature_entry_with_substitutions(callable, typed, names, &[])
}

pub(super) fn callable_signature_entry_with_substitutions(
    callable: &UnitCallableSignature,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    substitutions: &[BTreeMap<UnitSymbolId, UnitTypeId>],
) -> SignatureEntry {
    let mut params = Vec::with_capacity(callable.parameters().len());
    let mut param_labels = Vec::with_capacity(callable.parameters().len());
    let mut param_names = Vec::with_capacity(callable.parameters().len());
    for param in callable.parameters() {
        let pname = param.name().unwrap_or("_");
        let ty = format_unit_type_with_substitutions(param.ty(), typed, names, substitutions)
            .unwrap_or_else(|| "?".to_owned());
        let mode = match param.mode() {
            ParameterMode::Value => "own ",
            ParameterMode::Borrow => "",
            ParameterMode::Inout => "inout ",
        };
        let label = format!("{mode}{pname}: {ty}");
        param_names.push(pname.to_owned());
        param_labels.push(label.clone());
        params.push(ParameterInformation {
            label: ParameterLabel::Simple(label),
            documentation: None,
        });
    }
    let ret =
        format_unit_type_with_substitutions(callable.return_type(), typed, names, substitutions)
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
    let receiver_prefix = match callable.receiver().map(|r| r.mode()) {
        Some(ParameterMode::Value) => "own ",
        Some(ParameterMode::Inout) => "inout ",
        Some(ParameterMode::Borrow) | None => "",
    };
    SignatureEntry {
        info: SignatureInformation {
            label: format!(
                "{receiver_prefix}fun {}({}): {ret_clause}",
                callable.name(),
                param_labels.join(", ")
            ),
            documentation: None,
            parameters: Some(params),
            active_parameter: None,
        },
        param_names,
        doc_target: Some(callable.name_span()),
    }
}

pub(super) fn intrinsic_signature_entry(
    spec: &crate::completion::intrinsic_members::IntrinsicMemberSpec,
) -> SignatureEntry {
    let mut params = Vec::with_capacity(spec.params.len());
    let mut param_names = Vec::with_capacity(spec.params.len());
    for param in &spec.params {
        let raw_name = param.split(':').next().unwrap_or("").trim();
        let name = raw_name
            .strip_prefix("own ")
            .or_else(|| raw_name.strip_prefix("inout "))
            .unwrap_or(raw_name)
            .trim();
        param_names.push(name.to_owned());
        params.push(ParameterInformation {
            label: ParameterLabel::Simple(param.clone()),
            documentation: None,
        });
    }
    SignatureEntry {
        info: SignatureInformation {
            label: format!(
                "fun {}({}): {}",
                spec.name,
                spec.params.join(", "),
                spec.result_type
            ),
            documentation: None,
            parameters: Some(params),
            active_parameter: None,
        },
        param_names,
        doc_target: None,
    }
}

pub(super) fn function_type_signature_entry(
    name: &str,
    mut ty_id: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    substitutions: &[BTreeMap<UnitSymbolId, UnitTypeId>],
) -> Option<SignatureEntry> {
    let mut active_subst = substitutions;
    for _ in 0..8 {
        match typed.types().get(ty_id)? {
            lang_frontend::type_checking::UnitTypeKind::TypeParameter(sym) => {
                let (first, rest) = active_subst.split_first()?;
                if let Some(&target) = first.get(sym) {
                    ty_id = target;
                }
                active_subst = rest;
            }
            lang_frontend::type_checking::UnitTypeKind::Function {
                move_only,
                parameters,
                return_type,
            } => {
                let mut params = Vec::with_capacity(parameters.len());
                let mut param_labels = Vec::with_capacity(parameters.len());
                let mut param_names = Vec::with_capacity(parameters.len());
                for param in parameters {
                    let ty =
                        format_unit_type_with_substitutions(param.ty(), typed, names, active_subst)
                            .unwrap_or_else(|| "?".to_owned());
                    let mode = match param.mode() {
                        ParameterMode::Value => "own ",
                        ParameterMode::Borrow => "",
                        ParameterMode::Inout => "inout ",
                    };
                    let label = format!("{mode}{ty}");
                    param_names.push(String::new());
                    param_labels.push(label.clone());
                    params.push(ParameterInformation {
                        label: ParameterLabel::Simple(label),
                        documentation: None,
                    });
                }
                let ret =
                    format_unit_type_with_substitutions(*return_type, typed, names, active_subst)
                        .unwrap_or_else(|| "Unit".to_owned());
                let prefix = if *move_only { "move " } else { "" };
                return Some(SignatureEntry {
                    info: SignatureInformation {
                        label: format!("{name}: {prefix}({}) -> {ret}", param_labels.join(", ")),
                        documentation: None,
                        parameters: Some(params),
                        active_parameter: None,
                    },
                    param_names,
                    doc_target: None,
                });
            }
            _ => return None,
        }
    }
    None
}

/// 从调用左括号之后收集当前调用内的全部顶层具名实参名；
/// 若全文中存在与之匹配的顶层右括号（且未跨越未配对的 `}`/`]`），则扫描完整实参列表（包含光标之后），
/// 否则退回仅扫描光标之前的实参片段，避免未闭合调用误吞后续语句的赋值目标。
pub(super) fn collect_call_named_arguments<'a>(
    all_tokens: &[Lexeme],
    open_paren_end: usize,
    cursor_tokens_after_open_paren: &[Lexeme],
    text: &'a str,
) -> Vec<&'a str> {
    let full_after_open = all_tokens.partition_point(|t| t.span().start() < open_paren_end);
    let after_open = &all_tokens[full_after_open..];
    let slice = find_matching_close_paren(after_open)
        .map(|close_idx| &after_open[..close_idx])
        .unwrap_or(cursor_tokens_after_open_paren);
    collect_call_named_arguments_from_slice(slice, text)
}

fn find_matching_close_paren(tokens_after_open_paren: &[Lexeme]) -> Option<usize> {
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut brace_depth = 0usize;
    for (idx, tok) in tokens_after_open_paren.iter().enumerate() {
        match tok.kind() {
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => paren_depth += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) => {
                if paren_depth == 0 {
                    return (bracket_depth == 0 && brace_depth == 0).then_some(idx);
                }
                paren_depth -= 1;
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBracket)) => bracket_depth += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBracket)) => {
                if bracket_depth == 0 {
                    return None;
                }
                bracket_depth -= 1;
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) => brace_depth += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBrace)) => {
                if brace_depth == 0 {
                    return None;
                }
                brace_depth -= 1;
            }
            _ => {}
        }
    }
    None
}

fn collect_call_named_arguments_from_slice<'a>(
    tokens_after_open_paren: &[Lexeme],
    text: &'a str,
) -> Vec<&'a str> {
    let mut named_args = Vec::new();
    let mut arg_start = 0usize;
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut brace_depth = 0usize;
    let mut push_slice = |slice: &[Lexeme]| {
        if let [first, second, ..] = slice
            && crate::signature_help_kernel::is_named_argument_prefix(first.kind(), second.kind())
        {
            let name = &text[first.span().start()..first.span().end()];
            if !named_args.contains(&name) {
                named_args.push(name);
            }
        }
    };
    for (idx, tok) in tokens_after_open_paren.iter().enumerate() {
        match tok.kind() {
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => paren_depth += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) => {
                if paren_depth == 0 {
                    push_slice(&tokens_after_open_paren[arg_start..idx]);
                    return named_args;
                }
                paren_depth -= 1;
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBracket)) => bracket_depth += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBracket)) => {
                bracket_depth = bracket_depth.saturating_sub(1);
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) => brace_depth += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBrace)) => {
                brace_depth = brace_depth.saturating_sub(1);
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::Comma))
                if paren_depth == 0 && bracket_depth == 0 && brace_depth == 0 =>
            {
                push_slice(&tokens_after_open_paren[arg_start..idx]);
                arg_start = idx + 1;
            }
            _ => {}
        }
    }
    push_slice(&tokens_after_open_paren[arg_start..]);
    named_args
}

/// 根据已输入实参数量、全部已出现具名实参及当前具名实参前缀，选择最匹配的重载索引与参数索引。
pub(super) fn select_active_signature_and_parameter(
    entries: &[SignatureEntry],
    comma_count: u32,
    has_arg_tokens: bool,
    active_named_arg: Option<&str>,
    named_args: &[&str],
) -> (u32, u32) {
    let min_arity = comma_count as usize + 1;
    let matches_all_named = |e: &SignatureEntry| {
        named_args
            .iter()
            .all(|name| e.param_names.iter().any(|p| p == name))
    };
    if let Some(label) = active_named_arg {
        for (require_arity, require_all_named) in
            [(true, true), (false, true), (true, false), (false, false)]
        {
            if let Some((sig_idx, param_idx)) = entries
                .iter()
                .enumerate()
                .filter(|(_, e)| {
                    (!require_arity || e.param_names.len() >= min_arity)
                        && (!require_all_named || matches_all_named(e))
                })
                .find_map(|(i, e)| {
                    e.param_names
                        .iter()
                        .position(|p| p == label)
                        .map(|p| (i, p))
                })
            {
                return (sig_idx as u32, param_idx as u32);
            }
        }
    }
    if !named_args.is_empty()
        && let Some(idx) = entries
            .iter()
            .position(|e| e.param_names.len() >= min_arity && matches_all_named(e))
            .or_else(|| entries.iter().position(matches_all_named))
    {
        return (idx as u32, comma_count);
    }
    let active_signature = if comma_count > 0 || has_arg_tokens {
        entries
            .iter()
            .position(|e| e.param_names.len() >= min_arity)
            .unwrap_or(0) as u32
    } else {
        0
    };
    (active_signature, comma_count)
}

pub(super) fn active_named_argument<'a>(arg_tokens: &[Lexeme], text: &'a str) -> Option<&'a str> {
    let [first, second, ..] = arg_tokens else {
        return None;
    };
    if crate::signature_help_kernel::is_named_argument_prefix(first.kind(), second.kind()) {
        Some(&text[first.span().start()..first.span().end()])
    } else {
        None
    }
}

pub(super) fn explicit_type_args_between(
    tokens: &[Lexeme],
    callee_idx: usize,
    open_idx: usize,
    text: &str,
) -> Vec<String> {
    if open_idx <= callee_idx + 2 {
        return Vec::new();
    }
    if !matches!(
        tokens[callee_idx + 1].kind(),
        LexemeKind::Token(TokenKind::Symbol(Symbol::Less))
    ) || !matches!(
        tokens[open_idx - 1].kind(),
        LexemeKind::Token(TokenKind::Symbol(Symbol::Greater))
    ) {
        return Vec::new();
    }
    let inner = &tokens[callee_idx + 2..open_idx - 1];
    let mut args = Vec::new();
    let mut start = 0usize;
    let mut angle = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut push_arg = |slice: &[Lexeme]| {
        if let (Some(first), Some(last)) = (slice.first(), slice.last()) {
            let s = text[first.span().start()..last.span().end()].trim();
            if !s.is_empty() {
                args.push(s.to_owned());
            }
        }
    };
    for (i, tok) in inner.iter().enumerate() {
        match tok.kind() {
            LexemeKind::Token(TokenKind::Symbol(Symbol::Less)) => angle += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)) => {
                angle = angle.saturating_sub(1);
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => paren += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) => {
                paren = paren.saturating_sub(1);
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBracket)) => bracket += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBracket)) => {
                bracket = bracket.saturating_sub(1);
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::Comma))
                if angle == 0 && paren == 0 && bracket == 0 =>
            {
                push_arg(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    push_arg(&inner[start..]);
    args
}

pub(super) fn nominal_text_substitutions(
    nominal: &UnitNominalSignature,
    explicit_type_args: &[String],
) -> BTreeMap<UnitSymbolId, String> {
    if explicit_type_args.is_empty() || explicit_type_args.len() != nominal.type_parameters().len()
    {
        return BTreeMap::new();
    }
    nominal
        .type_parameters()
        .iter()
        .copied()
        .zip(explicit_type_args.iter().cloned())
        .collect()
}

pub(super) fn push_decl_signature(
    name: &str,
    sig: &UnitDeclarationSignature,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    out: &mut Vec<SignatureEntry>,
) {
    push_decl_signature_with_substitutions(name, sig, typed, names, &[], &[], out);
}

pub(super) fn push_decl_signature_with_substitutions(
    name: &str,
    sig: &UnitDeclarationSignature,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    substitutions: &[BTreeMap<UnitSymbolId, UnitTypeId>],
    explicit_type_args: &[String],
    out: &mut Vec<SignatureEntry>,
) {
    if let Some(callable) = sig.callable() {
        out.push(callable_signature_entry(callable, typed, names));
    } else if let Some(nominal) = sig.nominal()
        && matches!(nominal.kind(), NominalKind::Class | NominalKind::ValueClass)
    {
        let text_subst = if substitutions.is_empty() {
            nominal_text_substitutions(nominal, explicit_type_args)
        } else {
            BTreeMap::new()
        };
        out.push(fields_constructor_signature_entry_with_substitutions(
            name,
            nominal.fields(),
            typed,
            names,
            substitutions,
            &text_subst,
        ));
    } else if let Some(ty_id) = typed.symbol_type(sig.symbol()).or(Some(sig.ty()))
        && let Some(entry) = function_type_signature_entry(name, ty_id, typed, names, &[])
    {
        out.push(entry);
    }
}

pub(super) fn construction_substitutions_for_callee(
    typed: &CompilationUnitTypes,
    parsed_file: Option<&ParsedFile>,
    source_unit: SourceUnitId,
    callee_span: lang_frontend::source::Span,
    owner_decl_id: DeclarationId,
    owner_nominal: &UnitNominalSignature,
) -> Vec<BTreeMap<UnitSymbolId, UnitTypeId>> {
    let Some(parsed) = parsed_file else {
        return Vec::new();
    };
    let exprs = parsed.ast().expressions();
    let Some(result_ty) = exprs.iter().find_map(|(expr_id, node)| {
        let lang_frontend::parser::Expression::Call { mut callee, .. } = *node.payload() else {
            return None;
        };
        let matches_callee = loop {
            let Ok(callee_node) = exprs.get(callee) else {
                break false;
            };
            match callee_node.payload() {
                lang_frontend::parser::Expression::Group { expression } => callee = *expression,
                lang_frontend::parser::Expression::Name => break callee_node.span() == callee_span,
                lang_frontend::parser::Expression::Member { name_span, .. } => {
                    break *name_span == callee_span;
                }
                _ => break false,
            }
        };
        if !matches_callee {
            return None;
        }
        let key = lang_frontend::type_checking::UnitExpressionId::new(source_unit, expr_id);
        typed
            .constructions()
            .iter()
            .find(|c| c.expression() == key)
            .map(|c| c.result_type())
            .or_else(|| typed.expression_type(key))
    }) else {
        return Vec::new();
    };
    let mut cur = result_ty;
    for _ in 0..8 {
        match typed.types().get(cur) {
            Some(
                UnitTypeKind::EnumCase { root, .. }
                | UnitTypeKind::Nullable(root)
                | UnitTypeKind::StaticSelf(root),
            ) => cur = *root,
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) if *declaration == owner_decl_id && !arguments.is_empty() => {
                return vec![crate::ide_features::nominal_type_substitutions(
                    owner_nominal,
                    arguments,
                )];
            }
            _ => break,
        }
    }
    Vec::new()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_super_interface_signatures(
    iface_decl: &UnitDeclaration,
    iface_nominal: &UnitNominalSignature,
    iface_args: &[UnitTypeId],
    callee_name: &str,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_files: &[ParsedFile],
    source_unit: SourceUnitId,
    cursor_offset: usize,
    entries: &mut Vec<SignatureEntry>,
) {
    type SigKey = (String, super::CallableSignatureKey);
    let base_subst = crate::ide_features::nominal_type_substitutions(iface_nominal, iface_args);
    let mut declared_by: Vec<(SigKey, Vec<DeclarationId>)> = Vec::new();
    let mut record_decl = |sig_key: SigKey, owner_id: DeclarationId| {
        if let Some((_, owners)) = declared_by.iter_mut().find(|(k, _)| *k == sig_key) {
            if !owners.contains(&owner_id) {
                owners.push(owner_id);
            }
        } else {
            declared_by.push((sig_key, vec![owner_id]));
        }
    };

    let direct_subst = [base_subst.clone()];
    for m in iface_nominal.members() {
        if m.name() == callee_name
            && !crate::scope_query::is_abstract_interface_method(parsed_files, m.name_span())
        {
            let key = (
                m.name().to_owned(),
                super::callable_signature_key(m, typed, names, &direct_subst),
            );
            record_decl(key, iface_decl.id());
        }
    }
    let mut super_ifaces = Vec::new();
    for &super_ty in iface_nominal.interfaces() {
        let Some(UnitTypeKind::Nominal {
            declaration: super_id,
            arguments: super_args,
        }) = typed.types().get(super_ty)
        else {
            continue;
        };
        let Some(super_decl) = names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == *super_id)
        else {
            continue;
        };
        let Some(super_nominal) = typed
            .signatures()
            .declaration(*super_id)
            .and_then(|s| s.nominal())
        else {
            continue;
        };
        let subst = [
            crate::ide_features::nominal_type_substitutions(super_nominal, super_args),
            base_subst.clone(),
        ];
        for m in super_nominal.members() {
            if m.name() == callee_name
                && !crate::scope_query::is_abstract_interface_method(parsed_files, m.name_span())
            {
                let key = (
                    m.name().to_owned(),
                    super::callable_signature_key(m, typed, names, &subst),
                );
                record_decl(key, *super_id);
            }
        }
        super_ifaces.push((super_decl, super_nominal, subst));
    }

    let is_shadowed = |owner_id: DeclarationId, key: &SigKey| {
        declared_by
            .iter()
            .find(|(k, _)| k == key)
            .is_some_and(|(_, owners)| {
                owners.iter().any(|&other| {
                    other != owner_id
                        && typed
                            .signatures()
                            .declaration(other)
                            .and_then(|s| s.nominal())
                            .is_some_and(|other_nom| {
                                other_nom.interfaces().iter().any(|&ty| {
                                    matches!(
                                        typed.types().get(ty),
                                        Some(UnitTypeKind::Nominal { declaration, .. })
                                            if *declaration == owner_id
                                    )
                                })
                            })
                })
            })
    };

    let inside = crate::scope_query::is_inside_nominal_decl(
        parsed_files,
        iface_decl,
        source_unit,
        cursor_offset,
    );
    for m in iface_nominal.members() {
        if m.name() == callee_name
            && crate::scope_query::member_accessible(
                names,
                source_unit,
                iface_decl,
                m.visibility(),
                inside,
            )
            && !crate::scope_query::is_abstract_interface_method(parsed_files, m.name_span())
        {
            entries.push(callable_signature_entry_with_substitutions(
                m,
                typed,
                names,
                &direct_subst,
            ));
        }
    }
    for (super_decl, super_nominal, subst) in super_ifaces {
        let inside_super = crate::scope_query::is_inside_nominal_decl(
            parsed_files,
            super_decl,
            source_unit,
            cursor_offset,
        );
        for m in super_nominal.members() {
            if m.name() != callee_name
                || !crate::scope_query::member_accessible(
                    names,
                    source_unit,
                    super_decl,
                    m.visibility(),
                    inside_super,
                )
                || crate::scope_query::is_abstract_interface_method(parsed_files, m.name_span())
            {
                continue;
            }
            let key = (
                m.name().to_owned(),
                super::callable_signature_key(m, typed, names, &subst),
            );
            if is_shadowed(super_decl.id(), &key) {
                continue;
            }
            entries.push(callable_signature_entry_with_substitutions(
                m, typed, names, &subst,
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_nominal_static_signatures(
    decl: &UnitDeclaration,
    nominal: &UnitNominalSignature,
    callee_name: &str,
    explicit_type_args: &[String],
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_files: &[ParsedFile],
    source_unit: SourceUnitId,
    cursor_offset: usize,
    entries: &mut Vec<SignatureEntry>,
) {
    let inside_decl =
        crate::scope_query::is_inside_nominal_decl(parsed_files, decl, source_unit, cursor_offset);
    for member in nominal.companion_members() {
        if member.name() == callee_name
            && crate::scope_query::member_accessible(
                names,
                source_unit,
                decl,
                member.visibility(),
                inside_decl,
            )
        {
            entries.push(callable_signature_entry(member, typed, names));
        }
    }
    if nominal.kind() == NominalKind::Object {
        let mut seen_sigs = Vec::new();
        for member in nominal.members() {
            if member.name() == callee_name
                && crate::scope_query::member_accessible(
                    names,
                    source_unit,
                    decl,
                    member.visibility(),
                    inside_decl,
                )
            {
                seen_sigs.push(super::callable_signature_key(member, typed, names, &[]));
                entries.push(callable_signature_entry(member, typed, names));
            }
        }
        for &iface_ty in nominal.interfaces() {
            let Some(UnitTypeKind::Nominal {
                declaration: iface_decl_id,
                arguments: iface_args,
            }) = typed.types().get(iface_ty)
            else {
                continue;
            };
            let Some(iface_decl) = names
                .index()
                .declarations()
                .iter()
                .find(|d| d.id() == *iface_decl_id)
            else {
                continue;
            };
            let Some(iface_nominal) = typed
                .signatures()
                .declaration(*iface_decl_id)
                .and_then(|s| s.nominal())
            else {
                continue;
            };
            let iface_subst = [crate::ide_features::nominal_type_substitutions(
                iface_nominal,
                iface_args,
            )];
            let inside_iface = crate::scope_query::is_inside_nominal_decl(
                parsed_files,
                iface_decl,
                source_unit,
                cursor_offset,
            );
            for member in iface_nominal.members() {
                if member.name() == callee_name
                    && crate::scope_query::member_accessible(
                        names,
                        source_unit,
                        iface_decl,
                        member.visibility(),
                        inside_iface,
                    )
                {
                    let key = super::callable_signature_key(member, typed, names, &iface_subst);
                    if !seen_sigs.contains(&key) {
                        seen_sigs.push(key);
                        entries.push(callable_signature_entry_with_substitutions(
                            member,
                            typed,
                            names,
                            &iface_subst,
                        ));
                    }
                }
            }
        }
    }
    for case in nominal.enum_cases() {
        if case.name() == callee_name && !case.payloads().is_empty() {
            let text_subst = nominal_text_substitutions(nominal, explicit_type_args);
            let mut entry = fields_constructor_signature_entry_with_substitutions(
                case.name(),
                case.payloads(),
                typed,
                names,
                &[],
                &text_subst,
            );
            entry.doc_target = Some(case.name_span());
            entries.push(entry);
        }
    }
}
