//! 在通过 Phase 2 的同一源单元中读取语法节点及解析身份，以及投影共用的小工具。

use crate::{
    ast::{AstNode, ExpressionId, ItemId, StatementId},
    name_resolution::{CompilationUnitNames, SourceUnitId, SymbolKind, UnitSymbolId},
    parser::{Expression, Item, Statement, SyntaxAst},
    source::Span as SourceSpan,
    type_checking::{
        BuiltinType, CompilationUnitTypes, Copyability, UnitConstantFacts, UnitExpressionId,
        UnitTypeId,
    },
};
use lang_frontend_kernel::input::{Span, TypeClass};

/// 把阶段错误转成范围外原因文本。
pub(super) fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// 前端区间转为内核的字节区间。
pub(super) fn bytes(span: SourceSpan) -> Span {
    Span {
        start: span.start(),
        end: span.end(),
    }
}

/// 值类型的内核类型分类：Copyable、词法资源或纯移动专属。
pub(super) fn type_class(
    typed: &CompilationUnitTypes,
    ty: UnitTypeId,
) -> Result<TypeClass, String> {
    match typed.copyability(ty) {
        Copyability::Copyable => Ok(TypeClass::Copyable),
        Copyability::MoveOnly => match typed.is_resource_type(ty) {
            Some(true) => Ok(TypeClass::LexicalResource),
            Some(false) => Ok(TypeClass::PureMoveOnly),
            None => Err("unresolved MoveOnly resource classification".into()),
        },
        _ => Err("unresolved value type".into()),
    }
}

/// 单元的常量事实；没有任何常量声明或使用时为 None。
pub(super) fn constant_facts(typed: &CompilationUnitTypes) -> Option<&UnitConstantFacts> {
    typed
        .constants()
        .filter(|c| !c.declarations().is_empty() || !c.uses().is_empty())
}

pub(super) struct Source<'a> {
    pub(super) ast: &'a SyntaxAst,
    pub(super) names: &'a CompilationUnitNames,
    pub(super) typed: &'a CompilationUnitTypes,
    pub(super) unit: SourceUnitId,
}

impl<'a> Source<'a> {
    pub(super) fn id(&self, expr: ExpressionId) -> UnitExpressionId {
        UnitExpressionId::new(self.unit, expr)
    }

    pub(super) fn item(&self, mut item: ItemId) -> Result<&'a Item, String> {
        loop {
            match self.ast.items().get(item).map_err(message)?.payload() {
                Item::Modified { declaration, .. } => item = *declaration,
                payload => return Ok(payload),
            }
        }
    }

    pub(super) fn expression(&self, expr: ExpressionId) -> Result<&'a AstNode<Expression>, String> {
        self.ast.expressions().get(expr).map_err(message)
    }

    pub(super) fn ungroup(&self, mut expr: ExpressionId) -> Result<ExpressionId, String> {
        while let Expression::Group { expression } = self.expression(expr)?.payload() {
            expr = *expression;
        }
        Ok(expr)
    }

    pub(super) fn statement(&self, id: StatementId) -> Result<&'a AstNode<Statement>, String> {
        self.ast.statements().get(id).map_err(message)
    }

    pub(super) fn block(&self, id: StatementId) -> Result<&'a [StatementId], String> {
        match self.statement(id)?.payload() {
            Statement::Block { elements } => Ok(elements),
            _ => Err("expected a function block".into()),
        }
    }

    pub(super) fn builtin(&self, kind: BuiltinType) -> Result<UnitTypeId, String> {
        self.typed
            .types()
            .builtin(kind)
            .ok_or_else(|| format!("missing {kind:?} type"))
    }

    pub(super) fn symbol_at(
        &self,
        name: SourceSpan,
        kind: SymbolKind,
    ) -> Result<UnitSymbolId, String> {
        self.names.source_units()[self.unit.index()]
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.span() == name && s.kind() == kind)
            .map(|s| UnitSymbolId::new(self.unit, s.id()))
            .ok_or_else(|| format!("missing {kind:?} declaration"))
    }
}
