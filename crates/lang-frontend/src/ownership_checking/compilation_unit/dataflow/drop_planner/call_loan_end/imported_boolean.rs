//! Bounded normal child loan of an imported formal used as a direct If selector.
//! The incoming Shared loan is not retired; only the actual pending call token is.
use super::{DropPlanner, UnitLoanFact};
use crate::{
    name_resolution::{ReferenceTarget, Scope, ScopeId, ScopeKind, SymbolKind, UnitSymbolId},
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitCallArgumentOwnershipKind, UnitLoanTarget,
    },
    parser::Expression,
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallTarget, UnitCallableTarget, UnitExpressionId,
    },
};
use std::collections::{BTreeMap, BTreeSet};

/// Immutable qualification index shared by child planners; no per-call scan.
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct ImportedBooleanSites
{
    sites: BTreeSet<(UnitExpressionId, UnitExpressionId, UnitSymbolId)>,
}

// The resolver appends a scope after its lexical parent. Resolve the nearest
// callable once per scope; malformed or forward parents fail closed rather
// than walking repeatedly or assuming a declaration's origin.
fn nearest_callable_scopes(scopes: &[Scope]) -> Vec<Option<ScopeId>> {
    let mut nearest = Vec::with_capacity(scopes.len());
    for (index, scope) in scopes.iter().enumerate() {
        let owner = if scope.id().index() != index {
            None
        } else if matches!(scope.kind(), ScopeKind::Function | ScopeKind::Lambda) {
            Some(scope.id())
        } else {
            scope
                .parent()
                .and_then(|parent| nearest.get(parent.index()))
                .copied()
                .flatten()
        };
        nearest.push(owner);
    }
    nearest
}

impl ImportedBooleanSites {
    fn collect(checker: &super::super::Checker<'_>) -> Self {
        let mut sites = BTreeSet::new();
        let typed = checker.typed;
        let Some(boolean) = typed.types().builtin(BuiltinType::Boolean) else {
            return Self { sites };
        };
        let Some(source) = checker
            .names
            .source_units()
            .get(checker.source_unit.index())
        else {
            return Self { sites };
        };
        let resolution = source.resolution();
        // Only actual named function Borrow formals, not lambda/local bindings.
        let mut formals = BTreeMap::new();
        // The canonical declaration table is ordered by SourceUnitId, then
        // source order. Locate this file's disjoint contiguous range by two
        // binary searches; signature lookup by DeclarationId is direct.
        let declarations = checker.names.index().declarations();
        let start = declarations.partition_point(|d| d.source_unit() < checker.source_unit);
        let end = declarations.partition_point(|d| d.source_unit() <= checker.source_unit);
        for declared in &declarations[start..end] {
            let Some(declaration) = typed.signatures().declaration(declared.id()) else {
                continue;
            };
            let Some(signature) = declaration.callable() else {
                continue;
            };
            if declared.source_unit() != checker.source_unit
                || declared.kind() != SymbolKind::Function
                || declaration.declaration() != declared.id()
                || declaration.symbol().source_unit() != checker.source_unit
                || signature.target() != UnitCallableTarget::Declaration(declaration.declaration())
                || signature.receiver().is_some()
                || !signature.type_parameters().is_empty()
                || !signature.has_body()
            {
                continue;
            }
            for formal in signature.parameters() {
                let Some(root) = formal.symbol() else {
                    continue;
                };
                if root.source_unit() == checker.source_unit
                    && formal.mode() == ParameterMode::Borrow
                    && formal.ty() == boolean
                {
                    formals
                        .entry(root)
                        .and_modify(|span| *span = None)
                        .or_insert(Some(formal.span()));
                }
            }
        }
        if formals.is_empty() {
            return Self { sites };
        }

        // Exact source reference scope, so a captured outer formal cannot
        // borrow this contract from its enclosing declaration.
        let mut references = BTreeMap::new();
        for reference in resolution.references() {
            let span = reference.span();
            if span.source_id() == checker.parsed.source_id() {
                references
                    .entry((span.start(), span.end()))
                    .and_modify(|row| *row = None)
                    .or_insert(Some(reference));
            }
        }
        // Reuse the same completed checker suffix as pending registration;
        // ambiguous physical call rows can never qualify this bounded slice.
        let Some(source_loans) = checker.loans.get(checker.source_loan_base..) else {
            return Self { sites };
        };
        let mut call_loan_counts = BTreeMap::<_, usize>::new();
        for loan in source_loans {
            if loan.call().source_unit() == checker.source_unit
                && loan.argument().source_unit() == checker.source_unit
            {
                *call_loan_counts.entry(loan.call()).or_default() += 1;
            }
        }
        let scopes = resolution.scopes();
        let nearest = nearest_callable_scopes(scopes);
        let expressions = checker.parsed.ast().expressions();
        for (_, node) in expressions.iter() {
            let Expression::If {
                condition,
                else_branch: Some(_),
                ..
            } = node.payload()
            else {
                continue;
            };
            if call_loan_counts.get(&checker.unit_expression(*condition)) != Some(&1) {
                continue;
            }
            let Ok(call) = expressions.get(*condition) else {
                continue;
            };
            let Expression::Call { arguments, .. } = call.payload() else {
                continue;
            };
            let [argument] = arguments.as_slice() else {
                continue;
            };
            let Ok(operand) = expressions.get(argument.value) else {
                continue;
            };
            if !matches!(operand.payload(), Expression::Name) {
                continue;
            }
            let span = operand.span();
            let Some(Some(reference)) = references.get(&(span.start(), span.end())) else {
                continue;
            };
            let ReferenceTarget::Symbol(symbol) = reference.target() else {
                continue;
            };
            let root = UnitSymbolId::new(checker.source_unit, *symbol);
            let Some(Some(formal_span)) = formals.get(&root) else {
                continue;
            };
            let Some(declared_symbol) = resolution.symbols().get(symbol.index()) else {
                continue;
            };
            let Some(declaration_scope) = scopes.get(declared_symbol.scope().index()) else {
                continue;
            };
            let Some(binding) = checker.bindings.get(&root) else {
                continue;
            };
            if declared_symbol.kind() != SymbolKind::ValueParameter
                || declared_symbol.is_synthetic()
                || declaration_scope.kind() != ScopeKind::Function
                || binding.symbol() != root
                || binding.kind() != OwnershipBindingKind::Shared
                || binding.declaration_span() != *formal_span
                || checker.reference_symbol(span) != Some(root)
                || typed.symbol_type(root) != Some(boolean)
            {
                continue;
            }
            if nearest.get(reference.scope().index()).copied().flatten()
                == Some(declaration_scope.id())
            {
                sites.insert((
                    checker.unit_expression(*condition),
                    checker.unit_expression(argument.value),
                    root,
                ));
            }
        }
        Self { sites }
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn observes_imported_boolean_selector(&self, loan: &UnitLoanFact) -> bool {
        let qualify = || {
            let checker = self.checker;
            let typed = checker.typed;
            let call = loan.call();
            let argument = loan.argument();
            if call.source_unit() != checker.source_unit
                || argument.source_unit() != checker.source_unit
                || loan.kind() != LoanKind::Shared
                || checker.call_dispatch.get(&call) != Some(&true)
                || !checker.entered_calls.contains(&call)
                || !checker.completed_arguments.contains(&argument)
            {
                return None;
            }
            let UnitLoanTarget::Place(place) = loan.target() else {
                return None;
            };
            let root = place.root();
            let boolean = typed.types().builtin(BuiltinType::Boolean)?;
            if !place.is_root()
                || root.source_unit() != checker.source_unit
                || checker.bindings.get(&root)?.kind() != OwnershipBindingKind::Shared
                || typed.symbol_type(root) != Some(boolean)
                || typed.expression_type(argument) != Some(boolean)
                || typed.expression_category(argument) != Some(ExpressionCategory::Place)
                || typed.copyability(boolean) != Copyability::Copyable
            {
                return None;
            }
            let consumer = self.direct_call_for_loan(loan, LoanKind::Shared)?;
            let UnitCallTarget::Declaration(declaration) = consumer.target() else {
                return None;
            };
            let declared = checker
                .names
                .index()
                .declarations()
                .get(declaration.index())?;
            let signature = typed.signatures().declaration(declaration)?.callable()?;
            let [formal] = signature.parameters() else {
                return None;
            };
            let [mapped] = consumer.arguments() else {
                return None;
            };
            let [contract] = checker.contracts_by_call.get(&call)?.as_slice() else {
                return None;
            };
            let nodes = checker.parsed.ast().expressions();
            let call_node = nodes.get(call.expression()).ok()?;
            let Expression::Call {
                callee,
                arguments,
                type_arguments,
                ..
            } = call_node.payload()
            else {
                return None;
            };
            let [authored] = arguments.as_slice() else {
                return None;
            };
            let argument_node = nodes.get(authored.value).ok()?;
            if declared.id() != declaration
                || declared.kind() != SymbolKind::Function
                || signature.target() != UnitCallableTarget::Declaration(declaration)
                || signature.receiver().is_some()
                || !signature.type_parameters().is_empty()
                || !signature.has_body()
                || signature.result_source() != CallableResultSource::Owned
                || signature.return_type() != boolean
                || formal.mode() != ParameterMode::Borrow
                || formal.ty() != boolean
                || formal
                    .symbol()
                    .is_none_or(|symbol| symbol.source_unit() != declared.source_unit())
                || consumer.expression() != call
                || consumer.receiver().is_some()
                || consumer.aborts()
                || consumer.return_type() != boolean
                || !consumer.instance().type_arguments().is_empty()
                || !type_arguments.is_empty()
                || !matches!(nodes.get(*callee).ok()?.payload(), Expression::Name)
                || authored.mode_marker.is_some()
                || authored.named_prefix.is_some()
                || checker.unit_expression(authored.value) != argument
                || !matches!(argument_node.payload(), Expression::Name)
                || checker.reference_symbol(argument_node.span()) != Some(root)
                || checker.place(authored.value).ok()?.as_ref() != Some(place)
                || mapped.argument_index() != 0
                || mapped.parameter_index() != 0
                || mapped.mode() != ParameterMode::Borrow
                || mapped.parameter_type() != boolean
                || mapped.category() != ExpressionCategory::Place
                || mapped.crosses_thread()
                || contract.call() != call
                || contract.argument() != argument
                || contract.parameter_index() != 0
                || contract.parameter_type() != boolean
                || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
                || contract.category() != ExpressionCategory::Place
                || contract.crosses_thread()
                || contract.parameter_span() != Some(formal.span())
                || loan.parameter_span() != Some(formal.span())
                || contract.argument_span() != argument_node.span()
                || contract.loan_begin_span() != loan.begin_span()
                || loan.begin_span() != argument_node.span()
                || contract.call_span() != call_node.span()
                || typed.expression_falls_through(call) != Some(true)
            {
                return None;
            }
            // Qualify the same actual pending token for normal removal and
            // projection. Neither end_span nor empty pending state is proof.
            self.imported_boolean_sites
                .get_or_init(|| ImportedBooleanSites::collect(checker))
                .sites
                .contains(&(call, argument, root))
                .then_some(())
        };
        qualify().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_callable_scope_index_keeps_exact_owner_in_linear_depth() {
        // The same linear-depth structure that previously incurred repeated
        // ancestor walks: each nested scope has one parent and will be queried.
        // Both nested lambda and nested function stop outer-formal authority.
        let mut scopes = vec![
            Scope::new(ScopeId(0), None, ScopeKind::File, None),
            Scope::new(ScopeId(1), Some(ScopeId(0)), ScopeKind::Function, None),
        ];
        for i in 2..4096 {
            let kind = match i {
                1024 => ScopeKind::Lambda,
                2048 => ScopeKind::Function,
                _ => ScopeKind::Block,
            };
            scopes.push(Scope::new(ScopeId(i), Some(ScopeId(i - 1)), kind, None));
        }
        let nearest = nearest_callable_scopes(&scopes);
        assert_eq!(nearest.len(), scopes.len());
        assert_eq!(nearest[0], None);
        assert!(
            nearest[1..1024]
                .iter()
                .all(|scope| *scope == Some(ScopeId(1)))
        );
        assert!(
            nearest[1024..2048]
                .iter()
                .all(|scope| *scope == Some(ScopeId(1024)))
        );
        assert!(
            nearest[2048..]
                .iter()
                .all(|scope| *scope == Some(ScopeId(2048)))
        );
        // Corrupt forward parent cannot authorize access to a later callable.
        assert_eq!(
            nearest_callable_scopes(&[
                Scope::new(ScopeId(0), Some(ScopeId(1)), ScopeKind::Block, None),
                Scope::new(ScopeId(1), None, ScopeKind::Function, None),
            ]),
            [None, Some(ScopeId(1))]
        );
    }

    #[test]
    fn nested_lambda_reference_does_not_inherit_declaring_function_scope() {
        use crate::ownership_checking::compilation_unit::formed_tests::Fixture;
        let source = "package app\nfun select(x: Boolean): Boolean = x\nfun run(callback: () -> Boolean): Boolean = callback()\nfun f(flag: Boolean): Boolean = run({ if (select(flag)) true else false })";
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("app/main.ko", source, rooted);
            let source_unit = fixture.source(0);
            let names = fixture.names.names();
            let resolution = names.source_units()[source_unit.index()].resolution();
            let expressions = fixture.parsed[0].ast().expressions();
            let call = expressions
                .get(fixture.expression(0, "select(flag)"))
                .unwrap();
            let Expression::Call { arguments, .. } = call.payload() else {
                panic!("actual selector call");
            };
            let [argument] = arguments.as_slice() else {
                panic!("actual selector operand");
            };
            let span = expressions.get(argument.value).unwrap().span();
            let [reference] = resolution
                .references()
                .iter()
                .filter(|r| r.span() == span)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual operand reference");
            };
            let ReferenceTarget::Symbol(symbol) = reference.target() else {
                panic!("actual captured formal");
            };
            let formal = &resolution.symbols()[symbol.index()];
            assert_eq!(formal.kind(), SymbolKind::ValueParameter);
            let scopes = resolution.scopes();
            let formal_scope = scopes.get(formal.scope().index()).unwrap();
            assert_eq!(formal_scope.kind(), ScopeKind::Function);
            let nearest = nearest_callable_scopes(scopes);
            let use_scope = nearest[reference.scope().index()].expect("actual callable use scope");
            assert_ne!(use_scope, formal_scope.id());
            assert_eq!(scopes[use_scope.index()].kind(), ScopeKind::Lambda);
        }
    }
}
