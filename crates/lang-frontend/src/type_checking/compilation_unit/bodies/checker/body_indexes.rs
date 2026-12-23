//! 只依赖已封闭的 AST 和名称结果。重放保留索引，每轮另建全部可变检查状态。
use super::*;
use std::cell::OnceCell;

type ConstructorWhileCallables = OnceCell<BTreeMap<(usize, usize), Option<Span>>>;

pub(super) struct BodyIndexes<'a> {
    pub(super) syntactic_boolean_outcomes: Vec<SyntacticBooleanOutcomes<'a>>,
    pub(super) expression_uses: Vec<Vec<ExpressionUse>>,
    pub(super) references: BTreeMap<(SourceUnitId, usize, usize, u8), UnitReferenceTarget>,
    pub(super) symbols_by_span: BTreeMap<(SourceUnitId, usize, usize, u8), UnitSymbolId>,
    pub(super) stable_flow_symbols: BTreeSet<UnitSymbolId>,
    pub(super) shared_function_formals: BTreeSet<UnitSymbolId>,
    pub(super) constant_declaration_count: usize,
    pub(super) constructor_while_callables: Vec<ConstructorWhileCallables>,
}

impl<'a> BodyIndexes<'a> {
    pub(super) fn new(
        names: &CompilationUnitNames,
        files: &[&'a ParsedFile],
        signatures: &CompilationUnitSignatures,
    ) -> Self {
        #[cfg(test)]
        replay_cost::INDEX_BUILDS.set(replay_cost::INDEX_BUILDS.get() + 1);
        let references = names
            .references()
            .iter()
            .filter_map(|reference| {
                reference.namespace().map(|namespace| {
                    (
                        (
                            reference.source_unit(),
                            reference.span().start(),
                            reference.span().end(),
                            namespace_rank(namespace),
                        ),
                        reference.target().clone(),
                    )
                })
            })
            .collect();
        let symbols_by_span = names
            .source_units()
            .iter()
            .flat_map(|unit| {
                unit.resolution().symbols().iter().map(move |symbol| {
                    (
                        (
                            unit.source_unit(),
                            symbol.span().start(),
                            symbol.span().end(),
                            namespace_rank(symbol.namespace()),
                        ),
                        UnitSymbolId::new(unit.source_unit(), symbol.id()),
                    )
                })
            })
            .collect();
        let expression_uses = files
            .iter()
            .map(|file| collect_expression_uses(file))
            .collect();
        let syntactic_boolean_outcomes = files
            .iter()
            .map(|file| SyntacticBooleanOutcomes::new(file.ast()))
            .collect();
        let constant_declaration_count = names
            .index()
            .source_units()
            .iter()
            .map(|source| {
                files[source.id().index()]
                    .ast()
                    .items()
                    .iter()
                    .filter(|(_, node)| matches!(node.payload(), Item::Constant { .. }))
                    .count()
            })
            .sum();
        let shared_function_formals = signatures
            .declarations()
            .iter()
            .filter_map(|declaration| declaration.callable())
            .flat_map(|callable| callable.parameters())
            .filter(|parameter| parameter.mode() == ParameterMode::Borrow)
            .filter_map(|parameter| parameter.symbol())
            .collect();
        Self {
            shared_function_formals,
            syntactic_boolean_outcomes,
            expression_uses,
            references,
            symbols_by_span,
            stable_flow_symbols: BTreeSet::new(),
            constant_declaration_count,
            constructor_while_callables: (0..files.len()).map(|_| OnceCell::new()).collect(),
        }
    }
}
