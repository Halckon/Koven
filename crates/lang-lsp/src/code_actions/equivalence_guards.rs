//! 重构动作共用的等价性守卫：checked 算术、上下文类型依赖，以及对改写结果的统一语法复核。

use std::collections::BTreeMap;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    lexer::{LexemeKind, TriviaKind, lex},
    name_resolution::SourceUnitId,
    parser::{
        BinaryOperator, Expression, IntegerLiteralKind, LiteralKind, ParsedFile, PrefixOperator,
        Statement, parse_file,
    },
    source::{SourceId, SourceMap, Span},
    type_checking::{
        BuiltinType, CompilationUnitTypes, UnitCallTarget, UnitExpressionId, UnitTypeId,
        UnitTypeKind,
    },
};
use lsp_types::{
    CodeActionOrCommand, DocumentChangeOperation, DocumentChanges, OneOf, TextEdit, Uri,
    WorkspaceEdit,
};

use crate::{definition::callable_signature_for_target, position_adapter::byte_offset};

fn expression_kind(
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
) -> Option<&UnitTypeKind> {
    typed
        .expression_type(UnitExpressionId::new(source_unit, expr_id))
        .and_then(|ty| typed.types().get(ty))
}

/// 该节点自身是否为可能溢出或除零 abort 的整数运算；类型未知时保守返回 `true`。
pub(super) fn is_checked_arithmetic(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
) -> bool {
    let exprs = parsed.ast().expressions();
    let Ok(node) = exprs.get(expr_id) else {
        return true;
    };
    match *node.payload() {
        Expression::Binary {
            operator:
                BinaryOperator::Add
                | BinaryOperator::Subtract
                | BinaryOperator::Multiply
                | BinaryOperator::Divide
                | BinaryOperator::Remainder,
            ..
        } => {}
        Expression::Prefix {
            operator: PrefixOperator::Minus,
            operand,
            ..
        } if !exprs
            .get(operand)
            .is_ok_and(|inner| matches!(inner.payload(), Expression::Literal(_))) => {}
        _ => return false,
    }
    !matches!(
        expression_kind(typed, source_unit, expr_id),
        Some(UnitTypeKind::Builtin(
            BuiltinType::Float | BuiltinType::Double | BuiltinType::String
        ))
    )
}

/// `span` 内是否含有可能 abort 的整数运算。
pub(super) fn contains_checked_arithmetic(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    span: Span,
) -> bool {
    parsed.ast().expressions().iter().any(|(id, node)| {
        let inner = node.span();
        inner.source_id() == span.source_id()
            && span.start() <= inner.start()
            && inner.end() <= span.end()
            && is_checked_arithmetic(typed, parsed, source_unit, id)
    })
}

/// 显式标注是否可证明冗余：去掉它之后，初始化式仍独立推断出同一类型。
pub(super) fn annotation_is_redundant(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    initializer: ExpressionId,
    symbol_type: UnitTypeId,
) -> bool {
    if typed.expression_type(UnitExpressionId::new(source_unit, initializer)) != Some(symbol_type) {
        return false;
    }
    match typed.types().get(symbol_type) {
        None
        | Some(
            UnitTypeKind::Error
            | UnitTypeKind::Deferred(_)
            | UnitTypeKind::IntegerLiteral(_)
            | UnitTypeKind::Builtin(BuiltinType::Nothing),
        ) => return false,
        // 可空上下文会把非空结果记为可空类型，无法从记录的类型反推原结果类型。
        Some(UnitTypeKind::Nullable(_)) => {
            let mut inner = initializer;
            while let Ok(node) = parsed.ast().expressions().get(inner) {
                match *node.payload() {
                    Expression::Group { expression } => inner = expression,
                    Expression::Prefix { .. } | Expression::Call { .. } => return false,
                    _ => break,
                }
            }
        }
        Some(_) => {}
    }
    type_is_context_free(typed, parsed, source_unit, initializer)
}

/// 表达式记录的类型是否不依赖外层期望类型。
///
/// 期望类型会沿字面量、`if`/`when` 分支、泛型调用和字面量算术向内传播，因此“记录类型等于
/// 标注类型”本身不能证明标注冗余。只放行能逐层证明的形式，其余保守返回 `false`。
pub(super) fn type_is_context_free(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
) -> bool {
    let unit_expression = UnitExpressionId::new(source_unit, expr_id);
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    let Some(kind) = expression_kind(typed, source_unit, expr_id) else {
        return false;
    };
    let context_free = |inner| type_is_context_free(typed, parsed, source_unit, inner);
    // 控制流分支的结果必须各自独立得到与整体相同的类型。
    let branch_is_context_free = |branch: StatementId| {
        branch_tail(parsed, branch).is_some_and(|tail| {
            let ty = typed.expression_type(UnitExpressionId::new(source_unit, tail));
            matches!(
                ty.and_then(|ty| typed.types().get(ty)),
                Some(UnitTypeKind::Builtin(BuiltinType::Nothing))
            ) || (ty == typed.expression_type(unit_expression) && context_free(tail))
        })
    };
    match node.payload() {
        Expression::Name
        | Expression::This
        | Expression::Member { .. }
        | Expression::SuperMember { .. }
        | Expression::Index { .. }
        | Expression::String { .. }
        | Expression::TypeTest { .. }
        | Expression::Cast { .. }
        | Expression::Prefix {
            operator: PrefixOperator::Not,
            ..
        } => true,
        Expression::Literal(literal) => match literal {
            LiteralKind::Integer(IntegerLiteralKind::Unsuffixed) => matches!(
                kind,
                UnitTypeKind::Builtin(BuiltinType::Int) | UnitTypeKind::IntegerLiteral(_)
            ),
            LiteralKind::Integer(_) => {
                matches!(
                    kind,
                    UnitTypeKind::Builtin(BuiltinType::Long | BuiltinType::Int)
                )
            }
            LiteralKind::Float(_) => {
                matches!(kind, UnitTypeKind::Builtin(BuiltinType::Double))
            }
            LiteralKind::Char | LiteralKind::Boolean(_) => {
                !matches!(kind, UnitTypeKind::Nullable(_))
            }
            LiteralKind::Null => false,
        },
        Expression::Group { expression } => context_free(*expression),
        Expression::Prefix { operand, .. } | Expression::NonNullAssert { operand, .. } => {
            context_free(*operand)
        }
        Expression::Propagate { value, .. } => context_free(*value),
        Expression::Binary {
            left,
            operator,
            right,
            ..
        } => match operator {
            BinaryOperator::LogicalAnd
            | BinaryOperator::LogicalOr
            | BinaryOperator::Equal
            | BinaryOperator::NotEqual
            | BinaryOperator::Less
            | BinaryOperator::Greater
            | BinaryOperator::LessEqual
            | BinaryOperator::GreaterEqual
            | BinaryOperator::In
            | BinaryOperator::NotIn => true,
            // 左操作数的独立类型决定右侧字面量的类型。
            BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::Divide
            | BinaryOperator::Remainder
            | BinaryOperator::Shl
            | BinaryOperator::Shr
            | BinaryOperator::Ushr
            | BinaryOperator::BitwiseAnd
            | BinaryOperator::BitwiseXor
            | BinaryOperator::BitwiseOr => context_free(*left),
            BinaryOperator::Elvis
            | BinaryOperator::To
            | BinaryOperator::InclusiveRange
            | BinaryOperator::ExclusiveRange => context_free(*left) && context_free(*right),
        },
        Expression::If {
            then_branch,
            else_branch: Some(else_branch),
            ..
        } => branch_is_context_free(*then_branch) && branch_is_context_free(*else_branch),
        Expression::When { entries, .. } => entries
            .iter()
            .all(|entry| branch_is_context_free(entry.body)),
        Expression::Call {
            callee,
            type_arguments_span,
            arguments,
            ..
        } => {
            if type_arguments_span.is_some() {
                return true;
            }
            if let Some(call) = typed
                .calls()
                .iter()
                .find(|call| call.expression() == unit_expression)
            {
                if matches!(call.target(), UnitCallTarget::FunctionValue) {
                    return true;
                }
                if let Some(callable) = callable_signature_for_target(typed, call.target()) {
                    return callable.type_parameters().is_empty();
                }
            }
            match kind {
                UnitTypeKind::Nominal { arguments, .. } => arguments.is_empty(),
                // 未公开签名的内建调用：结果若是字面量默认类型，或只由 receiver 决定，则与上下文无关。
                UnitTypeKind::Builtin(
                    BuiltinType::Int
                    | BuiltinType::Double
                    | BuiltinType::Boolean
                    | BuiltinType::Char
                    | BuiltinType::String,
                ) => true,
                _ => {
                    arguments.is_empty()
                        && parsed
                            .ast()
                            .expressions()
                            .get(*callee)
                            .is_ok_and(|node| matches!(node.payload(), Expression::Member { .. }))
                }
            }
        }
        _ => false,
    }
}

/// 控制流分支产生结果的末尾表达式；末项不是表达式或分支为空时返回 `None`。
pub(super) fn branch_tail(parsed: &ParsedFile, branch: StatementId) -> Option<ExpressionId> {
    let mut statement = branch;
    loop {
        match parsed.ast().statements().get(statement).ok()?.payload() {
            Statement::Expression { expression } => return Some(*expression),
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                statement = *elements.last()?;
            }
            _ => return None,
        }
    }
}

/// 改写前后都必须满足的语法事实。
struct SyntaxFacts {
    diagnostics: usize,
    /// `f<T>(...)` 形式的调用数；`g(a < b, c > (d))` 会被解析成这种调用。
    generic_calls: usize,
    /// 按空白规范化的注释文本与出现次数。
    comments: BTreeMap<String, usize>,
}

impl SyntaxFacts {
    fn of(text: &str) -> Option<Self> {
        let mut sources = SourceMap::new();
        let source = sources.add_source("code-action.ko", text.to_owned()).ok()?;
        let lexed = lex(&sources, source).ok()?;
        let parsed = parse_file(&sources, &lexed).ok()?;
        let mut comments = BTreeMap::new();
        for lexeme in lexed.lexemes() {
            if matches!(
                lexeme.kind(),
                LexemeKind::Trivia(TriviaKind::LineComment | TriviaKind::BlockComment)
            ) {
                let raw = sources.slice(lexeme.span()).ok()?;
                let normalized = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                *comments.entry(normalized).or_insert(0) += 1;
            }
        }
        let generic_calls = parsed
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| {
                matches!(
                    node.payload(),
                    Expression::Call {
                        type_arguments_span: Some(_),
                        ..
                    }
                )
            })
            .count();
        Some(Self {
            diagnostics: parsed.diagnostics().len(),
            generic_calls,
            comments,
        })
    }

    fn preserved_by(&self, after: &Self) -> bool {
        after.diagnostics <= self.diagnostics
            && after.generic_calls <= self.generic_calls
            && self.comments.iter().all(|(comment, count)| {
                after
                    .comments
                    .get(comment)
                    .is_some_and(|kept| kept >= count)
            })
    }
}

/// 从 `first` 起复核新增的重构动作：改写不得引入语法诊断、凭空形成泛型调用或丢失注释。
pub(super) fn retain_syntax_preserving_refactors(
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    first: usize,
    actions: &mut Vec<CodeActionOrCommand>,
) {
    if actions.len() == first {
        return;
    }
    let Some(before) = SyntaxFacts::of(text) else {
        actions.truncate(first);
        return;
    };
    let mut index = 0;
    actions.retain(|action| {
        index += 1;
        let (true, CodeActionOrCommand::CodeAction(action)) = (index > first, action) else {
            return true;
        };
        action
            .edit
            .as_ref()
            .and_then(|edit| rewritten_text(sources, source_id, text, uri, edit))
            .and_then(|updated| SyntaxFacts::of(&updated))
            .is_some_and(|after| before.preserved_by(&after))
    });
}

/// 在内存中应用动作对当前文档的编辑；range 无效或互相重叠时返回 `None`。
fn rewritten_text(
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    edit: &WorkspaceEdit,
) -> Option<String> {
    let mut edits: Vec<&TextEdit> = Vec::new();
    if let Some(changes) = &edit.changes {
        edits.extend(changes.get(uri).into_iter().flatten());
    }
    if let Some(DocumentChanges::Operations(operations)) = &edit.document_changes {
        for operation in operations {
            if let DocumentChangeOperation::Edit(document) = operation
                && document.text_document.uri == *uri
            {
                edits.extend(document.edits.iter().map(|edit| match edit {
                    OneOf::Left(edit) => edit,
                    OneOf::Right(edit) => &edit.text_edit,
                }));
            }
        }
    }
    let mut spans = Vec::with_capacity(edits.len());
    for edit in edits {
        let start = byte_offset(sources, source_id, edit.range.start).ok()??;
        let end = byte_offset(sources, source_id, edit.range.end).ok()??;
        spans.push((start, end, edit.new_text.as_str()));
    }
    // 稳定排序保留同一位置多条插入的给定顺序。
    spans.sort_by_key(|&(start, end, _)| (start, end));
    let mut updated = String::with_capacity(text.len());
    let mut copied = 0;
    for (start, end, new_text) in spans {
        updated.push_str(text.get(copied..start)?);
        updated.push_str(new_text);
        copied = end;
    }
    updated.push_str(text.get(copied..)?);
    Some(updated)
}
