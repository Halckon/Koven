//! SPEC-0392 §894 `Flip '<op>'` 二元表达式翻转重构：
//! - 支持 `==`/`!=`/`<`/`<=`/`>`/`>=`/`*`/`&&`/`||` 以及数值类型 `+` 的左右操作数互换与关系符同步反转。
//! - 严格排除 `String` 字符串拼接 `+`、非交换运算符（`-`/`/`/`%`）、左右文本相同的无意义翻转，
//!   无法证明无副作用/无陷阱的操作数（函数调用、索引、`!!`、`?`、`as`、非常量非零除数等），
//!   以及存在跨操作数判空（`== null`/`!= null`）或类型收窄（`is`/`!is`）依赖的 `&&`/`||`。
//! - 按 Koven Pratt 运算符优先级与左结合性为互换后的操作数补充必要括号，防止语义/整数截断结果漂移。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{
        BinaryOperator, CastOperator, Expression, LiteralKind, ParsedFile, PrefixOperator,
        StringPart,
    },
    source::{SourceId, SourceMap, Span},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    code_actions::{
        build_single_file_edits, equivalence_guards::contains_checked_arithmetic, ranges_overlap,
    },
    position_adapter::{PositionMappingError, span_range},
};

const MAX_PURITY_DEPTH: usize = 32;

struct FlipCandidate {
    op_matches: bool,
    span_len: usize,
    left_id: ExpressionId,
    right_id: ExpressionId,
    left_span: Span,
    operator_span: Span,
    right_span: Span,
    operator: BinaryOperator,
    original_op: &'static str,
    flipped_op: &'static str,
}

/// 为与 `requested_range` 重叠的最内层可安全翻转二元表达式生成 `Flip '<op>'` 重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_flip_binary_refactors(
    typed: &CompilationUnitTypes,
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
    let exprs = parsed.ast().expressions();
    let mut best: Option<FlipCandidate> = None;

    for (expr_id, node) in exprs.iter() {
        let Expression::Binary {
            left,
            operator,
            operator_span,
            right,
        } = *node.payload()
        else {
            continue;
        };
        if operator_span.source_id() != source_id {
            continue;
        }
        let expr_range = span_range(sources, node.span())?;
        if !ranges_overlap(expr_range, requested_range) {
            continue;
        }
        let Some((original_op, flipped_op)) = flippable_operator(operator) else {
            continue;
        };
        if operator == BinaryOperator::Add && !is_numeric_expression(typed, source_unit, expr_id) {
            continue;
        }
        let Ok(left_node) = exprs.get(left) else {
            continue;
        };
        let Ok(right_node) = exprs.get(right) else {
            continue;
        };
        if matches!(left_node.payload(), Expression::Error)
            || matches!(right_node.payload(), Expression::Error)
        {
            continue;
        }
        if !is_provably_pure_operand(parsed, left, text, 0)
            || !is_provably_pure_operand(parsed, right, text, 0)
        {
            continue;
        }
        if matches!(
            operator,
            BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr
        ) && (logical_operands_have_narrowing_dependency(parsed, left, right, text)
            // 短路保护着右侧：可能 abort 的整数运算换到左侧后会无条件求值。
            || contains_checked_arithmetic(typed, parsed, source_unit, node.span()))
        {
            continue;
        }
        let left_span = left_node.span();
        let right_span = right_node.span();
        if left_span.end() > operator_span.start() || operator_span.end() > right_span.start() {
            continue;
        }
        let Some(left_txt) = text.get(left_span.start()..left_span.end()) else {
            continue;
        };
        let Some(right_txt) = text.get(right_span.start()..right_span.end()) else {
            continue;
        };
        if left_txt.trim() == right_txt.trim() {
            continue;
        }

        let op_range = span_range(sources, operator_span)?;
        let op_matches = ranges_overlap(op_range, requested_range);
        let candidate = FlipCandidate {
            op_matches,
            span_len: node.span().len(),
            left_id: left,
            right_id: right,
            left_span,
            operator_span,
            right_span,
            operator,
            original_op,
            flipped_op,
        };
        let is_better = best.as_ref().is_none_or(|cur| {
            (candidate.op_matches, std::cmp::Reverse(candidate.span_len))
                > (cur.op_matches, std::cmp::Reverse(cur.span_len))
        });
        if is_better {
            best = Some(candidate);
        }
    }

    let Some(cand) = best else {
        return Ok(());
    };
    let Some(left_txt) = text.get(cand.left_span.start()..cand.left_span.end()) else {
        return Ok(());
    };
    let Some(right_txt) = text.get(cand.right_span.start()..cand.right_span.end()) else {
        return Ok(());
    };

    let new_left = format_flipped_operand(parsed, cand.right_id, cand.operator, true, right_txt);
    let new_right = format_flipped_operand(parsed, cand.left_id, cand.operator, false, left_txt);

    let mut edits = vec![
        TextEdit::new(span_range(sources, cand.left_span)?, new_left),
        TextEdit::new(span_range(sources, cand.right_span)?, new_right),
    ];
    if cand.flipped_op != cand.original_op {
        edits.push(TextEdit::new(
            span_range(sources, cand.operator_span)?,
            cand.flipped_op.to_owned(),
        ));
    }
    let edit = build_single_file_edits(uri, doc_version, edits, supports_document_changes);
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: format!("Flip '{}'", cand.original_op),
        kind: Some(CodeActionKind::REFACTOR_REWRITE),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

fn flippable_operator(op: BinaryOperator) -> Option<(&'static str, &'static str)> {
    match op {
        BinaryOperator::Equal => Some(("==", "==")),
        BinaryOperator::NotEqual => Some(("!=", "!=")),
        BinaryOperator::Less => Some(("<", ">")),
        BinaryOperator::Greater => Some((">", "<")),
        BinaryOperator::LessEqual => Some(("<=", ">=")),
        BinaryOperator::GreaterEqual => Some((">=", "<=")),
        BinaryOperator::Add => Some(("+", "+")),
        BinaryOperator::Multiply => Some(("*", "*")),
        BinaryOperator::LogicalAnd => Some(("&&", "&&")),
        BinaryOperator::LogicalOr => Some(("||", "||")),
        _ => None,
    }
}

/// 仅放行可证明无副作用、无短路改变且无除零/越界/解包陷阱的操作数。
///
/// 整数溢出不在此判定内：只有跨短路边界移动操作数时才可观察，由调用方另行检查。
pub(super) fn is_provably_pure_operand(
    parsed: &ParsedFile,
    expr_id: ExpressionId,
    text: &str,
    depth: usize,
) -> bool {
    if depth >= MAX_PURITY_DEPTH {
        return false;
    }
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    match node.payload() {
        Expression::Name | Expression::This | Expression::Literal(_) => true,
        Expression::Group { expression } => {
            is_provably_pure_operand(parsed, *expression, text, depth + 1)
        }
        Expression::Member { receiver, .. } => {
            is_provably_pure_operand(parsed, *receiver, text, depth + 1)
        }
        Expression::String { parts } => parts.iter().all(|part| match part {
            StringPart::Text(_) => true,
            StringPart::Interpolation { expression, .. } => {
                is_provably_pure_operand(parsed, *expression, text, depth + 1)
            }
            StringPart::Error(_) => false,
        }),
        Expression::Prefix {
            operator, operand, ..
        } => match operator {
            PrefixOperator::Not | PrefixOperator::Plus => {
                is_provably_pure_operand(parsed, *operand, text, depth + 1)
            }
            PrefixOperator::Minus => {
                let inner = unwrap_groups(parsed, *operand);
                parsed.ast().expressions().get(inner).is_ok_and(|n| {
                    matches!(
                        n.payload(),
                        Expression::Literal(LiteralKind::Integer(_) | LiteralKind::Float(_))
                    )
                })
            }
        },
        Expression::TypeTest { expression, .. } => {
            is_provably_pure_operand(parsed, *expression, text, depth + 1)
        }
        Expression::Cast {
            operator: CastOperator::SafeAs,
            expression,
            ..
        } => is_provably_pure_operand(parsed, *expression, text, depth + 1),
        Expression::Binary {
            left,
            operator,
            right,
            ..
        } => {
            if !is_provably_pure_operand(parsed, *left, text, depth + 1)
                || !is_provably_pure_operand(parsed, *right, text, depth + 1)
            {
                return false;
            }
            match operator {
                BinaryOperator::Divide | BinaryOperator::Remainder => {
                    is_provably_nonzero_numeric_literal(parsed, *right, text)
                }
                BinaryOperator::Multiply
                | BinaryOperator::Add
                | BinaryOperator::Subtract
                | BinaryOperator::Shl
                | BinaryOperator::Shr
                | BinaryOperator::Ushr
                | BinaryOperator::BitwiseAnd
                | BinaryOperator::BitwiseXor
                | BinaryOperator::BitwiseOr
                | BinaryOperator::Elvis
                | BinaryOperator::Less
                | BinaryOperator::Greater
                | BinaryOperator::LessEqual
                | BinaryOperator::GreaterEqual
                | BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::LogicalAnd
                | BinaryOperator::LogicalOr => true,
                BinaryOperator::InclusiveRange
                | BinaryOperator::ExclusiveRange
                | BinaryOperator::To
                | BinaryOperator::In
                | BinaryOperator::NotIn => false,
            }
        }
        _ => false,
    }
}

#[derive(Default)]
struct NarrowingTargets {
    names: BTreeSet<String>,
    has_unknown_or_this: bool,
}

/// 检测 `&&` / `||` 左右操作数之间是否存在判空（`== null`/`!= null`）或类型收窄（`is`/`!is`）依赖。
/// 任何一侧对某绑定做判空/类型测试且另一侧引用同一根绑定（或收窄 `this`/无法静态归约目标）时均禁止翻转。
fn logical_operands_have_narrowing_dependency(
    parsed: &ParsedFile,
    left: ExpressionId,
    right: ExpressionId,
    text: &str,
) -> bool {
    let mut left_guards = NarrowingTargets::default();
    let mut right_guards = NarrowingTargets::default();
    collect_narrowing_targets(parsed, left, text, 0, &mut left_guards);
    collect_narrowing_targets(parsed, right, text, 0, &mut right_guards);

    if left_guards.has_unknown_or_this || right_guards.has_unknown_or_this {
        return true;
    }
    if left_guards.names.is_empty() && right_guards.names.is_empty() {
        return false;
    }

    if !left_guards.names.is_empty() {
        let mut right_refs = BTreeSet::new();
        if !collect_referenced_names(parsed, right, text, 0, &mut right_refs)
            || left_guards.names.iter().any(|n| right_refs.contains(n))
        {
            return true;
        }
    }
    if !right_guards.names.is_empty() {
        let mut left_refs = BTreeSet::new();
        if !collect_referenced_names(parsed, left, text, 0, &mut left_refs)
            || right_guards.names.iter().any(|n| left_refs.contains(n))
        {
            return true;
        }
    }
    false
}

fn collect_narrowing_targets(
    parsed: &ParsedFile,
    expr_id: ExpressionId,
    text: &str,
    depth: usize,
    out: &mut NarrowingTargets,
) {
    if depth >= MAX_PURITY_DEPTH {
        out.has_unknown_or_this = true;
        return;
    }
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        out.has_unknown_or_this = true;
        return;
    };
    match *node.payload() {
        Expression::Group { expression } => {
            collect_narrowing_targets(parsed, expression, text, depth + 1, out);
        }
        Expression::Prefix {
            operator: PrefixOperator::Not,
            operand,
            ..
        } => {
            collect_narrowing_targets(parsed, operand, text, depth + 1, out);
        }
        Expression::TypeTest { expression, .. } => {
            record_narrowing_root(parsed, expression, text, depth + 1, out);
        }
        Expression::Binary {
            left,
            operator: BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr,
            right,
            ..
        } => {
            collect_narrowing_targets(parsed, left, text, depth + 1, out);
            collect_narrowing_targets(parsed, right, text, depth + 1, out);
        }
        Expression::Binary {
            left,
            operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
            right,
            ..
        } => {
            let left_null = is_null_literal(parsed, left);
            let right_null = is_null_literal(parsed, right);
            if left_null && !right_null {
                record_narrowing_root(parsed, right, text, depth + 1, out);
            } else if right_null && !left_null {
                record_narrowing_root(parsed, left, text, depth + 1, out);
            } else {
                collect_narrowing_targets(parsed, left, text, depth + 1, out);
                collect_narrowing_targets(parsed, right, text, depth + 1, out);
            }
        }
        _ => {}
    }
}

fn record_narrowing_root(
    parsed: &ParsedFile,
    expr_id: ExpressionId,
    text: &str,
    depth: usize,
    out: &mut NarrowingTargets,
) {
    if depth >= MAX_PURITY_DEPTH {
        out.has_unknown_or_this = true;
        return;
    }
    let inner = unwrap_groups(parsed, expr_id);
    let Ok(node) = parsed.ast().expressions().get(inner) else {
        out.has_unknown_or_this = true;
        return;
    };
    match *node.payload() {
        Expression::Name => {
            if let Some(name) = text.get(node.span().start()..node.span().end()) {
                out.names.insert(name.trim().to_owned());
            } else {
                out.has_unknown_or_this = true;
            }
        }
        Expression::Member { receiver, .. } => {
            record_narrowing_root(parsed, receiver, text, depth + 1, out);
        }
        _ => {
            out.has_unknown_or_this = true;
        }
    }
}

fn is_null_literal(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    let inner = unwrap_groups(parsed, expr_id);
    parsed
        .ast()
        .expressions()
        .get(inner)
        .is_ok_and(|n| matches!(n.payload(), Expression::Literal(LiteralKind::Null)))
}

fn collect_referenced_names(
    parsed: &ParsedFile,
    expr_id: ExpressionId,
    text: &str,
    depth: usize,
    out: &mut BTreeSet<String>,
) -> bool {
    if depth >= MAX_PURITY_DEPTH {
        return false;
    }
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    match node.payload() {
        Expression::Literal(_) | Expression::This => true,
        Expression::Name => {
            let Some(name) = text.get(node.span().start()..node.span().end()) else {
                return false;
            };
            out.insert(name.trim().to_owned());
            true
        }
        Expression::Group { expression } => {
            collect_referenced_names(parsed, *expression, text, depth + 1, out)
        }
        Expression::Member { receiver, .. } => {
            collect_referenced_names(parsed, *receiver, text, depth + 1, out)
        }
        Expression::String { parts } => parts.iter().all(|part| match part {
            StringPart::Text(_) => true,
            StringPart::Interpolation { expression, .. } => {
                collect_referenced_names(parsed, *expression, text, depth + 1, out)
            }
            StringPart::Error(_) => false,
        }),
        Expression::Prefix { operand, .. } => {
            collect_referenced_names(parsed, *operand, text, depth + 1, out)
        }
        Expression::TypeTest { expression, .. } | Expression::Cast { expression, .. } => {
            collect_referenced_names(parsed, *expression, text, depth + 1, out)
        }
        Expression::Binary { left, right, .. } => {
            collect_referenced_names(parsed, *left, text, depth + 1, out)
                && collect_referenced_names(parsed, *right, text, depth + 1, out)
        }
        _ => false,
    }
}

fn unwrap_groups(parsed: &ParsedFile, mut expr_id: ExpressionId) -> ExpressionId {
    for _ in 0..MAX_PURITY_DEPTH {
        let Ok(node) = parsed.ast().expressions().get(expr_id) else {
            break;
        };
        if let Expression::Group { expression } = *node.payload() {
            expr_id = expression;
        } else {
            break;
        }
    }
    expr_id
}

fn is_provably_nonzero_numeric_literal(
    parsed: &ParsedFile,
    expr_id: ExpressionId,
    text: &str,
) -> bool {
    let inner = unwrap_groups(parsed, expr_id);
    let Ok(node) = parsed.ast().expressions().get(inner) else {
        return false;
    };
    let is_numeric = match node.payload() {
        Expression::Literal(LiteralKind::Integer(_) | LiteralKind::Float(_)) => true,
        Expression::Prefix {
            operator: PrefixOperator::Plus | PrefixOperator::Minus,
            operand,
            ..
        } => {
            let lit = unwrap_groups(parsed, *operand);
            parsed.ast().expressions().get(lit).is_ok_and(|n| {
                matches!(
                    n.payload(),
                    Expression::Literal(LiteralKind::Integer(_) | LiteralKind::Float(_))
                )
            })
        }
        _ => false,
    };
    if !is_numeric {
        return false;
    }
    let Some(raw) = text.get(node.span().start()..node.span().end()) else {
        return false;
    };
    let trimmed = raw
        .trim()
        .trim_start_matches(['+', '-'])
        .trim()
        .trim_end_matches(['u', 'U', 'l', 'L', 'f', 'F']);
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        return hex
            .bytes()
            .any(|b| matches!(b, b'1'..=b'9' | b'a'..=b'f' | b'A'..=b'F'));
    }
    if let Some(bin) = trimmed
        .strip_prefix("0b")
        .or_else(|| trimmed.strip_prefix("0B"))
    {
        return bin.bytes().any(|b| b == b'1');
    }
    let mantissa = trimmed
        .split_once(['e', 'E'])
        .map_or(trimmed, |(left, _)| left);
    mantissa.bytes().any(|b| matches!(b, b'1'..=b'9'))
}

fn format_flipped_operand(
    parsed: &ParsedFile,
    child_id: ExpressionId,
    parent_op: BinaryOperator,
    is_new_left: bool,
    raw_text: &str,
) -> String {
    let raw = raw_text.trim();
    let Ok(node) = parsed.ast().expressions().get(child_id) else {
        return raw.to_owned();
    };
    let needs_parens = match *node.payload() {
        Expression::Group { .. } => false,
        Expression::Binary {
            operator: child_op, ..
        } => binary_precedence(child_op) <= binary_precedence(parent_op),
        Expression::TypeTest { .. } => 6 <= binary_precedence(parent_op),
        Expression::Prefix {
            operator: PrefixOperator::Plus | PrefixOperator::Minus,
            ..
        } => !is_new_left && matches!(parent_op, BinaryOperator::Add | BinaryOperator::Multiply),
        _ => false,
    };
    if needs_parens {
        format!("({raw})")
    } else {
        raw.to_owned()
    }
}

const fn binary_precedence(op: BinaryOperator) -> u8 {
    match op {
        BinaryOperator::LogicalOr => 2,
        BinaryOperator::LogicalAnd => 3,
        BinaryOperator::Equal | BinaryOperator::NotEqual => 4,
        BinaryOperator::Less
        | BinaryOperator::Greater
        | BinaryOperator::LessEqual
        | BinaryOperator::GreaterEqual => 5,
        BinaryOperator::In | BinaryOperator::NotIn => 6,
        BinaryOperator::Elvis => 7,
        BinaryOperator::To => 8,
        BinaryOperator::InclusiveRange | BinaryOperator::ExclusiveRange => 9,
        BinaryOperator::BitwiseOr => 10,
        BinaryOperator::BitwiseXor => 11,
        BinaryOperator::BitwiseAnd => 12,
        BinaryOperator::Shl | BinaryOperator::Shr | BinaryOperator::Ushr => 13,
        BinaryOperator::Add | BinaryOperator::Subtract => 14,
        BinaryOperator::Multiply | BinaryOperator::Divide | BinaryOperator::Remainder => 15,
    }
}

fn is_numeric_expression(
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
) -> bool {
    let Some(ty_id) = typed.expression_type(UnitExpressionId::new(source_unit, expr_id)) else {
        return false;
    };
    matches!(
        typed.types().get(ty_id),
        Some(
            UnitTypeKind::IntegerLiteral(_)
                | UnitTypeKind::Builtin(
                    BuiltinType::Int
                        | BuiltinType::Long
                        | BuiltinType::UInt
                        | BuiltinType::ULong
                        | BuiltinType::Float
                        | BuiltinType::Double
                        | BuiltinType::Byte
                        | BuiltinType::Short
                        | BuiltinType::UByte
                        | BuiltinType::UShort
                )
        )
    )
}
