//! AST 表达式高度的有界记账。
//!
//! 左结合运算符链和后缀链由循环建立，不消耗 parser 递归深度，却会形成很深的左脊；名称解析、
//! 类型准入和所有权等阶段都沿 `parse_file` 产出的 AST 递归。因此文件入口用同一实现预算约束
//! 节点高度，超限时在 parser 边界受控失败，而不是让后续阶段耗尽宿主栈。

use crate::ast::{AstError, ExpressionId, NodeCategory, StatementId};

use super::{
    Expression, ExpressionAst, Item, MAX_RECURSION_DEPTH, ParserInternalError, Statement,
    StringPart, WhenCondition,
};

/// 与 AST 两张 table 按下标平行的高度表；statement 只传递其内部表达式的最大高度。
#[derive(Default)]
pub(super) struct AstHeights {
    expressions: Vec<usize>,
    statements: Vec<usize>,
}

impl AstHeights {
    /// 在插入 expression 前登记高度；超过实现预算时返回与递归超限相同的资源错误。
    pub(super) fn record_expression(
        &mut self,
        payload: &Expression,
    ) -> Result<(), ParserInternalError> {
        let height = self.tallest_child(payload)? + 1;
        if height > MAX_RECURSION_DEPTH {
            return Err(ParserInternalError::NestingLimitExceeded {
                limit: MAX_RECURSION_DEPTH,
            });
        }
        self.expressions.push(height);
        Ok(())
    }

    /// 在插入 statement 前登记高度；块自身的嵌套已由递归预算约束。
    pub(super) fn record_statement(
        &mut self,
        ast: &ExpressionAst,
        payload: &Statement,
    ) -> Result<(), ParserInternalError> {
        let height = match payload {
            Statement::Error => 0,
            Statement::Block { elements }
            | Statement::LambdaBody { elements }
            | Statement::ControlBody { elements } => {
                let mut tallest = 0;
                for element in elements {
                    tallest = tallest.max(self.statement(*element)?);
                }
                tallest
            }
            Statement::LocalVariable { declaration } => {
                match ast.items().get(*declaration)?.payload() {
                    Item::Variable { initializer, .. } => self.expression(*initializer)?,
                    // block 只允许简单变量声明；其他 Item 不拥有局部表达式。
                    _ => 0,
                }
            }
            Statement::LocalDestructuring { initializer, .. } => self.expression(*initializer)?,
            Statement::While {
                condition, body, ..
            } => self.expression(*condition)?.max(self.statement(*body)?),
            Statement::For { source, body, .. } => {
                self.expression(*source)?.max(self.statement(*body)?)
            }
            Statement::Loop { body, .. } => self.statement(*body)?,
            Statement::Expression { expression } => self.expression(*expression)?,
        };
        self.statements.push(height);
        Ok(())
    }

    fn tallest_child(&self, payload: &Expression) -> Result<usize, ParserInternalError> {
        Ok(match payload {
            Expression::Error
            | Expression::Name
            | Expression::This
            | Expression::Literal(_)
            | Expression::Break { .. }
            | Expression::Continue { .. }
            | Expression::SuperMember { .. } => 0,
            Expression::Group { expression }
            | Expression::Cast { expression, .. }
            | Expression::TypeTest { expression, .. } => self.expression(*expression)?,
            Expression::Prefix { operand, .. } | Expression::NonNullAssert { operand, .. } => {
                self.expression(*operand)?
            }
            Expression::Member { receiver, .. } => self.expression(*receiver)?,
            Expression::Propagate { value, .. } => self.expression(*value)?,
            Expression::Return { value, .. } => self.optional_expression(*value)?,
            Expression::CallableReference { receiver, .. } => {
                self.optional_expression(*receiver)?
            }
            Expression::Binary { left, right, .. } => {
                self.expression(*left)?.max(self.expression(*right)?)
            }
            Expression::Assignment { target, value, .. } => {
                self.expression(*target)?.max(self.expression(*value)?)
            }
            Expression::Index { receiver, index } => {
                self.expression(*receiver)?.max(self.expression(*index)?)
            }
            Expression::Call {
                callee, arguments, ..
            } => {
                let mut tallest = self.expression(*callee)?;
                for argument in arguments {
                    tallest = tallest.max(self.expression(argument.value)?);
                }
                tallest
            }
            Expression::String { parts } => {
                let mut tallest = 0;
                for part in parts {
                    if let StringPart::Interpolation { expression, .. } = part {
                        tallest = tallest.max(self.expression(*expression)?);
                    }
                }
                tallest
            }
            Expression::Lambda { body, .. } => self.statement(*body)?,
            Expression::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let mut tallest = self
                    .expression(*condition)?
                    .max(self.statement(*then_branch)?);
                if let Some(branch) = else_branch {
                    tallest = tallest.max(self.statement(*branch)?);
                }
                tallest
            }
            Expression::When {
                subject, entries, ..
            } => {
                let mut tallest = self.optional_expression(*subject)?;
                for entry in entries {
                    tallest = tallest.max(self.statement(entry.body)?);
                    for condition in &entry.conditions {
                        if let WhenCondition::Expression(expression)
                        | WhenCondition::Contains { expression, .. } = condition
                        {
                            tallest = tallest.max(self.expression(*expression)?);
                        }
                    }
                }
                tallest
            }
        })
    }

    fn optional_expression(&self, id: Option<ExpressionId>) -> Result<usize, ParserInternalError> {
        id.map_or(Ok(0), |id| self.expression(id))
    }

    fn expression(&self, id: ExpressionId) -> Result<usize, ParserInternalError> {
        lookup(&self.expressions, id.index(), NodeCategory::Expression)
    }

    fn statement(&self, id: StatementId) -> Result<usize, ParserInternalError> {
        lookup(&self.statements, id.index(), NodeCategory::Statement)
    }
}

fn lookup(
    heights: &[usize],
    index: usize,
    category: NodeCategory,
) -> Result<usize, ParserInternalError> {
    heights.get(index).copied().ok_or(
        AstError::InvalidNodeId {
            category,
            index,
            len: heights.len(),
        }
        .into(),
    )
}
