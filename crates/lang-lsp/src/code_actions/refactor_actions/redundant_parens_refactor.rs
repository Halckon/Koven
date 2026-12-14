//! SPEC-0392 §907：`Remove redundant parentheses` 重构（优先级与结合性严格安全，单行防 ASI 破坏）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{
        BinaryOperator, Expression, FunctionBody, FunctionForm, Item, ParsedFile, PrefixOperator,
        Statement, StringPart, WhenCondition,
    },
    source::{SourceId, SourceMap, Span},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::position_adapter::{PositionMappingError, span_range, utf16_position};

use super::super::{build_single_file_edit, ranges_overlap};

/// 针对单行内冗余的显式括号分组 `(...)` 提供 `Remove redundant parentheses` 重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_redundant_parens_refactors(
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
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();

    for (group_id, group_node) in parsed.ast().expressions().iter() {
        let Expression::Group {
            expression: inner_id,
        } = *group_node.payload()
        else {
            continue;
        };
        let group_span = group_node.span();
        if group_span.source_id() != source_id || group_span.end() < group_span.start() + 2 {
            continue;
        }
        let Some(group_raw) = text.get(group_span.start()..group_span.end()) else {
            continue;
        };
        if !group_raw.starts_with('(') || !group_raw.ends_with(')') || group_raw.contains('\n') {
            continue;
        }

        let open_range = Range::new(
            utf16_position(sources, source_id, group_span.start())?,
            utf16_position(sources, source_id, group_span.start() + 1)?,
        );
        let close_range = Range::new(
            utf16_position(sources, source_id, group_span.end() - 1)?,
            utf16_position(sources, source_id, group_span.end())?,
        );
        if !ranges_overlap(open_range, requested_range)
            && !ranges_overlap(close_range, requested_range)
        {
            continue;
        }

        let Ok(inner_node) = parsed.ast().expressions().get(inner_id) else {
            continue;
        };
        if matches!(
            inner_node.payload(),
            Expression::Error | Expression::Lambda { .. }
        ) {
            continue;
        }
        let inner_span = inner_node.span();
        let Some(inner_text) = text
            .get(inner_span.start()..inner_span.end())
            .map(str::trim)
        else {
            continue;
        };
        if inner_text.is_empty() {
            continue;
        }

        if would_glue_tokens(text, group_span, inner_text) {
            continue;
        }
        let parent = find_parent_context(parsed, group_id);
        if !is_group_redundant(typed, source_unit, inner_id, inner_node.payload(), parent) {
            continue;
        }
        if !handled.insert((group_span.start(), group_span.end())) {
            continue;
        }

        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(span_range(sources, group_span)?, inner_text.to_owned()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Remove redundant parentheses".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParentContext {
    Delimiter,
    Binary {
        operator: BinaryOperator,
        is_left: bool,
    },
    Prefix,
    MemberReceiver,
    PostfixOrCallee,
    Cast,
    TypeTest,
    Other,
}

fn find_parent_context(parsed: &ParsedFile, target: ExpressionId) -> ParentContext {
    for (_, node) in parsed.ast().expressions().iter() {
        match node.payload() {
            Expression::Group { expression } if *expression == target => {
                return ParentContext::Delimiter;
            }
            Expression::Binary {
                left,
                operator,
                right,
                ..
            } => {
                if *left == target {
                    return ParentContext::Binary {
                        operator: *operator,
                        is_left: true,
                    };
                }
                if *right == target {
                    return ParentContext::Binary {
                        operator: *operator,
                        is_left: false,
                    };
                }
            }
            Expression::Prefix { operand, .. } if *operand == target => {
                return ParentContext::Prefix;
            }
            Expression::Member { receiver, .. } if *receiver == target => {
                return ParentContext::MemberReceiver;
            }
            Expression::Call {
                callee, arguments, ..
            } => {
                if *callee == target {
                    return ParentContext::PostfixOrCallee;
                }
                if arguments.iter().any(|arg| arg.value == target) {
                    return ParentContext::Delimiter;
                }
            }
            Expression::Index { receiver, index } => {
                if *receiver == target {
                    return ParentContext::PostfixOrCallee;
                }
                if *index == target {
                    return ParentContext::Delimiter;
                }
            }
            Expression::NonNullAssert { operand, .. } if *operand == target => {
                return ParentContext::PostfixOrCallee;
            }
            Expression::Propagate { value, .. } if *value == target => {
                return ParentContext::PostfixOrCallee;
            }
            Expression::CallableReference {
                receiver: Some(receiver),
                ..
            } if *receiver == target => return ParentContext::PostfixOrCallee,
            Expression::Cast { expression, .. } if *expression == target => {
                return ParentContext::Cast;
            }
            Expression::TypeTest { expression, .. } if *expression == target => {
                return ParentContext::TypeTest;
            }
            Expression::Assignment {
                target: lhs, value, ..
            } => {
                if *lhs == target {
                    return ParentContext::Other;
                }
                if *value == target {
                    return ParentContext::Delimiter;
                }
            }
            Expression::Return {
                value: Some(val), ..
            } if *val == target => {
                return ParentContext::Delimiter;
            }
            Expression::If { condition, .. } if *condition == target => {
                return ParentContext::Delimiter;
            }
            Expression::When {
                subject, entries, ..
            } => {
                if *subject == Some(target) {
                    return ParentContext::Delimiter;
                }
                let in_cond = entries.iter().any(|entry| {
                    entry.conditions.iter().any(|cond| match cond {
                        WhenCondition::Expression(expr)
                        | WhenCondition::Contains {
                            expression: expr, ..
                        } => *expr == target,
                        WhenCondition::TypeTest { .. } => false,
                    })
                });
                if in_cond {
                    return ParentContext::Delimiter;
                }
            }
            Expression::String { parts }
                if parts.iter().any(|part| {
                    matches!(
                        part,
                        StringPart::Interpolation { expression, .. } if *expression == target
                    )
                }) =>
            {
                return ParentContext::Delimiter;
            }
            _ => {}
        }
    }

    for (_, stmt) in parsed.ast().statements().iter() {
        match *stmt.payload() {
            Statement::Expression { expression } if expression == target => {
                return ParentContext::Delimiter;
            }
            Statement::LocalDestructuring { initializer, .. } if initializer == target => {
                return ParentContext::Delimiter;
            }
            Statement::While { condition, .. } if condition == target => {
                return ParentContext::Delimiter;
            }
            Statement::For { source, .. } if source == target => {
                return ParentContext::Delimiter;
            }
            _ => {}
        }
    }

    for (_, item) in parsed.ast().items().iter() {
        match item.payload() {
            Item::Variable { initializer, .. } | Item::Constant { initializer, .. }
                if *initializer == target =>
            {
                return ParentContext::Delimiter;
            }
            Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Expression { expression, .. },
                        ..
                    },
                ..
            } if *expression == target => return ParentContext::Delimiter,
            _ => {}
        }
    }

    ParentContext::Other
}

fn is_group_redundant(
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    inner_id: ExpressionId,
    inner: &Expression,
    parent: ParentContext,
) -> bool {
    let is_non_literal_atom = matches!(
        inner,
        Expression::Name
            | Expression::This
            | Expression::String { .. }
            | Expression::Group { .. }
            | Expression::Call { .. }
            | Expression::Index { .. }
            | Expression::Member { .. }
    );
    let is_atom = is_non_literal_atom || matches!(inner, Expression::Literal(_));

    match parent {
        ParentContext::Delimiter => true,
        ParentContext::MemberReceiver | ParentContext::PostfixOrCallee => is_non_literal_atom,
        ParentContext::Prefix | ParentContext::Cast => is_atom,
        ParentContext::TypeTest => {
            is_atom
                || matches!(inner, Expression::Prefix { .. })
                || matches!(
                    inner,
                    Expression::Binary { operator, .. } if binary_precedence(*operator) > 6
                )
        }
        ParentContext::Binary {
            operator: parent_op,
            is_left,
        } => {
            if is_atom {
                return true;
            }
            if let Expression::Prefix {
                operator: inner_op, ..
            } = inner
            {
                let adjacent_sign = matches!(
                    (parent_op, inner_op),
                    (BinaryOperator::Add, PrefixOperator::Plus)
                        | (BinaryOperator::Subtract, PrefixOperator::Minus)
                );
                return !adjacent_sign;
            }
            let Expression::Binary {
                operator: inner_op, ..
            } = *inner
            else {
                return false;
            };
            let inner_prec = binary_precedence(inner_op);
            let parent_prec = binary_precedence(parent_op);
            if inner_prec > parent_prec {
                return true;
            }
            if inner_prec < parent_prec {
                return false;
            }
            if is_left {
                is_left_associative_binary(parent_op)
            } else {
                is_associative_same_op(typed, source_unit, inner_id, parent_op, inner_op)
            }
        }
        ParentContext::Other => false,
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

const fn is_left_associative_binary(op: BinaryOperator) -> bool {
    matches!(
        op,
        BinaryOperator::Multiply
            | BinaryOperator::Divide
            | BinaryOperator::Remainder
            | BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::To
            | BinaryOperator::Shl
            | BinaryOperator::Shr
            | BinaryOperator::Ushr
            | BinaryOperator::BitwiseAnd
            | BinaryOperator::BitwiseXor
            | BinaryOperator::BitwiseOr
            | BinaryOperator::LogicalAnd
            | BinaryOperator::LogicalOr
    )
}

fn is_associative_same_op(
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    inner_id: ExpressionId,
    parent: BinaryOperator,
    inner: BinaryOperator,
) -> bool {
    match (parent, inner) {
        (BinaryOperator::Add, BinaryOperator::Add)
        | (BinaryOperator::Multiply, BinaryOperator::Multiply) => {
            is_exact_integer_type(typed, source_unit, inner_id)
        }
        (BinaryOperator::LogicalAnd, BinaryOperator::LogicalAnd)
        | (BinaryOperator::LogicalOr, BinaryOperator::LogicalOr)
        | (BinaryOperator::BitwiseAnd, BinaryOperator::BitwiseAnd)
        | (BinaryOperator::BitwiseXor, BinaryOperator::BitwiseXor)
        | (BinaryOperator::BitwiseOr, BinaryOperator::BitwiseOr) => true,
        _ => false,
    }
}

/// 浮点加法/乘法不满足结合律（IEEE-754 舍入误差），且字符串/自定义类型 `+` 亦不可随意重排；
/// 仅对精确整数类型允许 `a + (b + c)` / `a * (b * c)` 结合律去括号。
fn is_exact_integer_type(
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
                        | BuiltinType::Byte
                        | BuiltinType::Short
                        | BuiltinType::UByte
                        | BuiltinType::UShort
                )
        )
    )
}

/// 防止删掉 `(` / `)` 后使外侧与内侧紧邻字符粘连成新词法单元（如 `return(x)` -> `returnx`、`in(xs)` -> `inxs`、`a+(+b)` -> `a++b`）。
fn would_glue_tokens(text: &str, group_span: Span, inner_text: &str) -> bool {
    let left_glues = text
        .get(..group_span.start())
        .and_then(|s| s.chars().next_back())
        .zip(inner_text.chars().next())
        .is_some_and(|(a, b)| chars_form_glued_token(a, b));
    let right_glues = inner_text
        .chars()
        .next_back()
        .zip(text.get(group_span.end()..).and_then(|s| s.chars().next()))
        .is_some_and(|(a, b)| chars_form_glued_token(a, b));
    left_glues || right_glues
}

fn chars_form_glued_token(left: char, right: char) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    if is_word(left) && is_word(right) {
        return true;
    }
    matches!(
        (left, right),
        ('+', '+')
            | ('-', '-')
            | ('-', '>')
            | ('/', '/')
            | ('/', '*')
            | ('*', '/')
            | ('=', '=')
            | ('!', '=')
            | ('<', '=')
            | ('>', '=')
            | ('&', '&')
            | ('|', '|')
            | ('?', '.')
            | ('?', ':')
            | ('.', '.')
            | (':', ':')
    )
}
