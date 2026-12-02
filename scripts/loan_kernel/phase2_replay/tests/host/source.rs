//! 在通过 Phase 2 的同一源单元中读取语法节点及解析身份。
use crate::host::message;
use lang_frontend::{
    ast::{AstNode, ExpressionId, ItemId, StatementId},
    name_resolution::{
        CompilationUnitNames, SourceUnitId, SymbolKind, UnitReferenceTarget, UnitSymbolId,
    },
    parser::{Expression, Item, Statement, SyntaxAst},
    source::Span as SourceSpan,
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeId},
};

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

    pub(super) fn statement(&self, id: StatementId) -> Result<&'a AstNode<Statement>, String> {
        self.ast.statements().get(id).map_err(message)
    }

    pub(super) fn block(&self, id: StatementId) -> Result<&'a [StatementId], String> {
        match self.statement(id)?.payload() {
            Statement::Block { elements } => Ok(elements),
            _ => Err("expected a function block".into()),
        }
    }

    pub(super) fn expr_statement(&self, id: StatementId) -> Result<ExpressionId, String> {
        match self.statement(id)?.payload() {
            Statement::Expression { expression } => Ok(*expression),
            _ => Err("requires a direct expression statement".into()),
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

    pub(super) fn named_symbol(&self, expr: ExpressionId) -> Result<UnitSymbolId, String> {
        let node = self.expression(expr)?;
        if matches!(node.payload(), Expression::Name)
            && let [r] = self.names.references_at(self.unit, node.span())
            && let UnitReferenceTarget::Symbol(symbol) = r.target()
        {
            return Ok(*symbol);
        }
        Err("expected a resolved direct local name".into())
    }
}
