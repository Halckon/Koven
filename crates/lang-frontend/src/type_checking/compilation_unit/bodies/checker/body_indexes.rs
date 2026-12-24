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
    pub(super) constant_declaration_count: usize,
    pub(super) constructor_while_callables: Vec<ConstructorWhileCallables>,
    /// `koven.builtin` 的顶层声明；其中的可信扩展属于内建环境，成员访问无需 import。
    /// 独立成包使 `import koven.core.*` 与用户的 `package koven.core` 都不受这些名字影响。
    pub(super) builtin_members: Vec<DeclarationId>,
}

impl<'a> BodyIndexes<'a> {
    pub(super) fn new(names: &CompilationUnitNames, files: &[&'a ParsedFile]) -> Self {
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
        let builtin_members = names
            .index()
            .declarations()
            .iter()
            .filter(|declaration| {
                names.index().packages()[declaration.package().index()]
                    .name()
                    .is_some_and(|package| package.segments() == ["koven", "builtin"])
            })
            .map(|declaration| declaration.id())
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
        Self {
            syntactic_boolean_outcomes,
            expression_uses,
            references,
            symbols_by_span,
            stable_flow_symbols: BTreeSet::new(),
            constant_declaration_count,
            builtin_members,
            constructor_while_callables: (0..files.len()).map(|_| OnceCell::new()).collect(),
        }
    }
}
