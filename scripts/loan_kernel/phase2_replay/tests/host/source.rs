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

pub(crate) struct Source<'a> {
    pub(crate) ast: &'a SyntaxAst,
    pub(crate) names: &'a CompilationUnitNames,
    pub(crate) typed: &'a CompilationUnitTypes,
    pub(crate) unit: SourceUnitId,
}

impl<'a> Source<'a> {
    pub(crate) fn id(&self, expr: ExpressionId) -> UnitExpressionId {
        UnitExpressionId::new(self.unit, expr)
    }

    pub(crate) fn item(&self, mut item: ItemId) -> Result<&'a Item, String> {
        loop {
            match self.ast.items().get(item).map_err(message)?.payload() {
                Item::Modified { declaration, .. } => item = *declaration,
                payload => return Ok(payload),
            }
        }
    }

    pub(crate) fn expression(&self, expr: ExpressionId) -> Result<&'a AstNode<Expression>, String> {
        self.ast.expressions().get(expr).map_err(message)
    }

    pub(crate) fn statement(&self, id: StatementId) -> Result<&'a AstNode<Statement>, String> {
        self.ast.statements().get(id).map_err(message)
    }

    pub(crate) fn block(&self, id: StatementId) -> Result<&'a [StatementId], String> {
        match self.statement(id)?.payload() {
            Statement::Block { elements } => Ok(elements),
            _ => Err("expected a function block".into()),
        }
    }

    pub(crate) fn expr_statement(&self, id: StatementId) -> Result<ExpressionId, String> {
        match self.statement(id)?.payload() {
            Statement::Expression { expression } => Ok(*expression),
            _ => Err("requires a direct expression statement".into()),
        }
    }

    pub(crate) fn builtin(&self, kind: BuiltinType) -> Result<UnitTypeId, String> {
        self.typed
            .types()
            .builtin(kind)
            .ok_or_else(|| format!("missing {kind:?} type"))
    }

    pub(crate) fn symbol_at(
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

    pub(crate) fn named_symbol(&self, expr: ExpressionId) -> Result<UnitSymbolId, String> {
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
