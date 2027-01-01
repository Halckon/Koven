//! Qualified call loan rows for exact receipt proof; duplicates remain ambiguous.
use super::{
    BorrowUseKey, HashMap, RefineDropIndex, UnitExpressionId, UnitLoanFact, UnitLoanTarget,
};
use lang_frontend::{name_resolution::UnitSymbolId, ownership_checking::LoanKind};
use std::collections::HashSet;

pub(super) struct Rows {
    by_use: HashMap<BorrowUseKey, Option<usize>>,
    counts: HashMap<UnitExpressionId, usize>,
    temporary_shared: HashSet<BorrowUseKey>,
}

impl RefineDropIndex {
    fn call_loan_rows(&self, facts: &[UnitLoanFact]) -> &Rows {
        self.exact_call_loans.get_or_init(|| {
            let mut by_use = HashMap::with_capacity(facts.len());
            let mut counts = HashMap::new();
            let mut temporary_shared = HashSet::new();
            for (ordinal, row) in facts.iter().enumerate() {
                #[cfg(test)]
                super::super::receiver_receipt::work_count::visit(|c| {
                    c.exact_call_loan_index_rows += 1
                });
                *counts.entry(row.call()).or_default() += 1;
                if is_temporary_shared(row, row.argument()) {
                    temporary_shared.insert((row.call(), row.argument()));
                }
                by_use
                    .entry((row.call(), row.argument()))
                    .and_modify(|prior| *prior = None)
                    .or_insert(Some(ordinal));
            }
            Rows {
                by_use,
                counts,
                temporary_shared,
            }
        })
    }

    pub(in crate::ssa::refine) fn call_loan_count(
        &self,
        call: UnitExpressionId,
        facts: &[UnitLoanFact],
    ) -> usize {
        self.call_loan_rows(facts)
            .counts
            .get(&call)
            .copied()
            .unwrap_or(0)
    }

    /// Exact identity, not the existence-only shared operand set.
    pub(in crate::ssa::refine) fn exact_call_loan<'a>(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        facts: &'a [UnitLoanFact],
    ) -> Option<&'a UnitLoanFact> {
        let rows = self.call_loan_rows(facts);
        #[cfg(test)]
        super::super::receiver_receipt::work_count::visit(|c| c.exact_call_loan_queries += 1);
        facts.get((*rows.by_use.get(&(call, argument))?)?)
    }
}

fn is_temporary_shared(row: &UnitLoanFact, argument: UnitExpressionId) -> bool {
    row.kind() == LoanKind::Shared && row.target() == &UnitLoanTarget::Temporary(argument)
}

impl super::super::RefineInputs<'_> {
    /// A synchronous argument borrows a specific direct field of a known root.
    pub(in crate::ssa::refine) fn has_shared_field_argument(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        root: UnitSymbolId,
        field: UnitSymbolId,
    ) -> bool {
        self.has_shared_call_place(call, argument, root, &[field])
    }

    /// Require the loan for this exact checked place and source argument.
    pub(in crate::ssa::refine) fn has_shared_call_place(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        root: UnitSymbolId,
        fields: &[UnitSymbolId],
    ) -> bool {
        let facts = self.owned.loans();
        let exact = self.drop_index.map_or_else(
            || {
                let mut rows = facts
                    .iter()
                    .filter(|row| row.call() == call && row.argument() == argument);
                let row = rows.next()?;
                rows.next().is_none().then_some(row)
            },
            |index| index.exact_call_loan(call, argument, facts),
        );
        exact.is_some_and(|loan| {
            loan.kind() == LoanKind::Shared
                && matches!(loan.target(), UnitLoanTarget::Place(place)
                    if place.root() == root && place.as_field_path() == Some(fields))
        })
    }

    /// A single Shared call loan of this exact temporary ends before its
    /// only cleanup at normal return. Both rows come from the same indexed
    /// ownership product; a matching argument type alone is not sufficient.
    pub(in crate::ssa::refine) fn closed_shared_temporary_argument(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> bool {
        use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};
        if call.source_unit() != self.source_unit || argument.source_unit() != self.source_unit {
            return false;
        }
        let Some(index) = self.drop_index else {
            return false;
        };
        let loans = self.owned.loans();
        let Some(loan) = index.exact_call_loan(call, argument, loans) else {
            return false;
        };
        if index.call_loan_count(call, loans) != 1
            || loan.kind() != LoanKind::Shared
            || loan.target() != &UnitLoanTarget::Temporary(argument)
        {
            return false;
        }
        let point = UnitDropPoint::CallReturn(call);
        let ends = self.owned.direct_call_loan_ends();
        let ([end], 1) = (
            index.direct_call_end_rows(point, ends),
            index.direct_call_end_count(call, ends),
        ) else {
            return false;
        };
        let Some(end) = ends.get(*end) else {
            return false;
        };
        if end.point() != point
            || end.loan() != loan
            || end.preceding_drops() != 0
            || end.preceding_call_loan_ends() != 0
        {
            return false;
        }
        let drops = self.owned.drops();
        let [drop] = index.emission_rows(point, drops) else {
            return false;
        };
        let Ok(node) = self.parsed.ast().expressions().get(argument.expression()) else {
            return false;
        };
        drops.get(*drop).is_some_and(|row| {
            row.point() == point
                && row.target() == UnitDropTarget::Temporary(argument)
                && row.value_origin() == node.span()
                && !row.is_conditional_temporary()
        })
    }

    /// The last inline operand has no later evaluation that could leave
    /// the call while its independent capture loans are live.
    pub(in crate::ssa::refine) fn direct_capture_argument(
        &self,
        call: UnitExpressionId,
        operand: UnitExpressionId,
        parameter: usize,
    ) -> Option<super::super::DirectCaptureWorker> {
        use lang_frontend::{parser::Expression, type_checking::ParameterMode};
        let route = self.direct_capture_calls?.get(&call)?.clone();
        let proof = self
            .source_plan
            .direct_capture_custody(self.source_token, call, operand)?;
        let typed = self.typed.call(call)?;
        let node = self
            .parsed
            .ast()
            .expressions()
            .get(call.expression())
            .ok()?;
        let Expression::Call { arguments, .. } = node.payload() else {
            return None;
        };
        let facts = self.owned.loans();
        let loan = self
            .drop_index
            .and_then(|index| index.exact_call_loan(call, operand, facts))?;
        if route.caller != self.source_token
            || route.outer_call != call
            || route.formation != operand
            || proof.parameter_index != parameter
            || proof.argument_index.checked_add(1) != Some(arguments.len())
            || arguments.last()?.value != operand.expression()
            || call.source_unit() != self.source_unit
            || typed.receiver().is_some() != proof.extension.is_some()
            || typed.aborts()
            || typed.prints_line()
            || typed.text_primitive().is_some()
            || typed.borrow_return().is_some()
            || self.owned.callback_cleanup(call).is_some()
            || self.owned.pending_owned_callable_at(call).is_some()
            || self.owned.named_callable_cleanup(call).is_some()
            || self.owned.computed_callee_cleanup(call).is_some()
            || self
                .source_plan
                .scoped_site(self.source_token, call)
                .is_some()
            || typed
                .arguments()
                .iter()
                .any(|arg| arg.mode() == ParameterMode::Inout)
            || !is_temporary_shared(loan, operand)
        {
            return None;
        }
        Some(route)
    }

    /// Copies into nullable storage borrow the exact computed argument, not an
    /// unrelated Place, receiver loan or another source unit's local ID.
    pub(in crate::ssa::refine) fn has_shared_argument_temporary(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> bool {
        let facts = self.owned.loans();
        self.drop_index.map_or_else(
            || {
                facts.iter().any(|row| {
                    row.call() == call
                        && row.argument() == argument
                        && is_temporary_shared(row, argument)
                })
            },
            |index| {
                #[cfg(test)]
                super::super::receiver_receipt::work_count::visit(|c| {
                    c.temporary_shared_call_loan_queries += 1
                });
                index
                    .call_loan_rows(facts)
                    .temporary_shared
                    .contains(&(call, argument))
            },
        )
    }
}

#[test]
fn nullable_borrow_results_index_temporary_arguments_once_per_unit() {
    use crate::ssa::{refine::receiver_receipt::work_count::observe, unit_lower_test_support};
    use lang_frontend::{
        name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
    };
    use std::fmt::Write as _;

    for n in [8, 16] {
        let mut text = String::from(
            "fun view(value: Int): borrow Int from value = value\nfun observe(value: Int?): Unit {}\n",
        );
        for i in 0..n {
            writeln!(
                text,
                "fun run{i}(value: Int): Unit {{ observe(view(value)) }}"
            )
            .unwrap();
        }
        text.push_str("fun entry(): Unit {\n");
        for i in 0..n {
            writeln!(text, "run{i}(7)").unwrap();
        }
        text.push_str("}\n");

        let mut sources = SourceMap::new();
        let (source, parsed) =
            unit_lower_test_support::parsed(&mut sources, "temporary-shared-count.ko", &text);
        let inputs = [SourceUnitInput::memory_document(source, &parsed)];
        let (environment, types) = standard_environments();
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == "entry")
            .unwrap()
            .id();
        let ((result, routes), counts) = observe(|| {
            crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources, &inputs, &names, &types, &typed, &owned, entry,
                )
            })
        });
        let (program, _) = result.expect("ordinary Unit with nested nullable argument");
        crate::ssa::verify::verify_program(&program).unwrap();
        assert_eq!(
            routes.iter().filter(|name| name.contains(".run")).count(),
            n
        );
        assert_eq!(
            counts.exact_call_loan_index_rows,
            owned.ownership().loans().len()
        );
        assert_eq!(counts.temporary_shared_call_loan_queries, 2 * n);
    }
}

// Real same-name, same-type field loans in two source units: the exact index
// must keep both the source-qualified call/argument and full place identity.
#[test]
fn indexed_owned_value_field_loans_do_not_alias_sibling_paths_or_sources() {
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    use lang_frontend::{
        name_resolution::{SourceUnitInput, UnitReferenceTarget},
        source::SourceMap,
        type_checking::{UnitAggregateProjectionReceiver, standard_environments},
    };
    const BODY: &str = "class Resource {}\nvalue class Holder(val first: Resource, val second: Resource)\nfun inspect(resource: Resource): Unit {}\nfun entry(own holder: Holder): Unit { inspect(holder.first); inspect(holder.second) }";
    let mut sources = SourceMap::new();
    let p = format!("package p\n{BODY}");
    let q = format!("package q\n{BODY}");
    let (p_source, p_file) = parsed(&mut sources, "p/main.ko", &p);
    let (q_source, q_file) = parsed(&mut sources, "q/main.ko", &q);
    let inputs = [
        SourceUnitInput::new("root", "p/main.ko", p_source, &p_file),
        SourceUnitInput::new("root", "q/main.ko", q_source, &q_file),
    ];
    let (names_env, type_env) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &names_env, &type_env);
    let names = names.names();
    let typed = typed.types();
    let facts = owned.ownership().loans();
    assert_eq!(facts.len(), 4);
    let index = RefineDropIndex::default();
    let mut observed = Vec::new();
    for (physical, file) in [(p_source, &p_file), (q_source, &q_file)] {
        let source = names
            .index()
            .source_units()
            .iter()
            .find(|row| row.source_id() == physical)
            .unwrap()
            .id();
        let expressions = file.ast().expressions();
        let exact = |text| {
            let [id] = expressions
                .iter()
                .filter_map(|(id, row)| (sources.slice(row.span()) == Ok(text)).then_some(id))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact source expression {text}")
            };
            UnitExpressionId::new(source, id)
        };
        for (call_text, arg_text) in [
            ("inspect(holder.first)", "holder.first"),
            ("inspect(holder.second)", "holder.second"),
        ] {
            let call = exact(call_text);
            let argument = exact(arg_text);
            let projection = typed.aggregate_projection(argument).unwrap();
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                panic!("actual field receiver")
            };
            let span = expressions.get(receiver.expression()).unwrap().span();
            let [reference] = names.references_at(source, span) else {
                panic!("actual owner symbol")
            };
            let UnitReferenceTarget::Symbol(root) = reference.target() else {
                panic!("actual owner")
            };
            let loan = index
                .exact_call_loan(call, argument, facts)
                .expect("exact actual indexed operand");
            let UnitLoanTarget::Place(place) = loan.target() else {
                panic!("actual field path")
            };
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(place.root(), *root);
            assert_eq!(place.as_field_path(), Some(&[projection.field()][..]));
            observed.push((call, argument, *root, projection.field(), loan));
        }
    }
    let [p_first, p_second, q_first, q_second] = observed.as_slice() else {
        panic!("four actual source operands")
    };
    assert_eq!(p_first.2, p_second.2);
    assert_eq!(q_first.2, q_second.2);
    assert_ne!(p_first.2, q_first.2);
    assert_ne!(p_first.3, p_second.3);
    assert_ne!(q_first.3, q_second.3);
    assert_eq!(p_first.0.expression(), q_first.0.expression());
    assert_eq!(p_first.1.expression(), q_first.1.expression());
    for (row, other) in [
        (p_first, p_second),
        (p_first, q_first),
        (q_second, p_second),
    ] {
        assert!(index.exact_call_loan(row.0, other.1, facts).is_none());
        assert!(index.exact_call_loan(other.0, row.1, facts).is_none());
        let UnitLoanTarget::Place(place) = row.4.target() else {
            unreachable!()
        };
        assert!(!(place.root() == other.2 && place.as_field_path() == Some(&[other.3][..])));
        assert_ne!(row.4, other.4);
    }
}

#[derive(Default)]
pub(super) struct NonSourceInoutRows {
    handoffs: std::cell::OnceCell<HashMap<UnitExpressionId, Option<usize>>>,
    string_operations: std::cell::OnceCell<HashMap<UnitExpressionId, Option<usize>>>,
}

impl super::RefineDropIndex {
    /// Authenticate the actual typed clone descriptor once per immutable Unit.
    /// Ownership effects are checked by the existing ordinary StringClone gate.
    pub(in crate::ssa::refine) fn non_source_inout_string_operation(
        &self,
        typed: &lang_frontend::type_checking::CompilationUnitTypes,
        expression: UnitExpressionId,
    ) -> Option<lang_frontend::type_checking::UnitStringOperationDescriptor> {
        let facts = typed.string_operations();
        let rows = self.non_source_inout.string_operations.get_or_init(|| {
            let mut rows = HashMap::new();
            for (ordinal, fact) in facts.iter().enumerate() {
                rows.entry(fact.expression())
                    .and_modify(|entry| *entry = None)
                    .or_insert(Some(ordinal));
            }
            rows
        });
        let fact = *facts.get((*rows.get(&expression)?)?)?;
        (fact.expression() == expression).then_some(fact)
    }

    pub(in crate::ssa::refine) fn non_source_inout_handoff<'a>(
        &self,
        call: UnitExpressionId,
        facts: &'a [lang_frontend::ownership_checking::UnitBorrowCallHandoffFact],
    ) -> Option<&'a lang_frontend::ownership_checking::UnitBorrowCallHandoffFact> {
        let rows = self.non_source_inout.handoffs.get_or_init(|| {
            let mut rows = std::collections::HashMap::new();
            for (ordinal, fact) in facts.iter().enumerate() {
                rows.entry(fact.source_loan().call())
                    .and_modify(|entry| *entry = None)
                    .or_insert(Some(ordinal));
            }
            rows
        });
        facts.get((*rows.get(&call)?)?)
    }
}
