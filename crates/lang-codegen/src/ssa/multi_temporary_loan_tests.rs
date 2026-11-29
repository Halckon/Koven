//! Ordinary two-literal source: route and receipt are separate capabilities.
use super::*;
pub(in crate::ssa) const SOURCE: &str =
    "fun inspect(a: String, b: String): Int = 1\nfun run(): Unit { inspect(\"left\", \"right\") }";
#[test]
pub(in crate::ssa) fn two_literal_caller_requires_real_refine_route() {
    check(false);
}
#[test]
pub(in crate::ssa) fn two_literal_call_requires_real_production_receipt() {
    check(true);
}
pub(in crate::ssa) fn check(receipt: bool) {
    let mut sources = SourceMap::new();
    let (source, parsed) = unit_lower_test_support::parsed(&mut sources, "two-literal.ko", SOURCE);
    let (environment, types) = standard_environments();
    let inputs = [SourceUnitInput::memory_document(source, &parsed)];
    let (names, typed, owned) =
        unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
    let regions = owned
        .ownership()
        .loan_action_observations()
        .iter()
        .flat_map(|o| o.regions())
        .collect::<Vec<_>>();
    let [region] = regions.as_slice() else {
        panic!("one actual region")
    };
    assert_eq!(region.protocol_version(), 1);
    assert_eq!(region.coverage(), UnitLoanActionCoverage::Complete);
    assert_eq!(region.action_ids().count(), 6);
    let run = names
        .names()
        .index()
        .declarations()
        .iter()
        .find(|d| d.name() == "run")
        .unwrap();
    let ((lowered, routes), receipts) = super::super::refine::temporary_receipt::observe(|| {
        super::super::refine::observe_routing(|| {
            super::super::unit_lower::lower_scalar_unit_with_entry(
                &sources,
                &inputs,
                &names,
                &types,
                &typed,
                &owned,
                run.id(),
            )
        })
    });
    let (program, entry) = lowered.unwrap();
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let caller = program.modules[0].function(entry).unwrap();
    assert_eq!(
        routes.as_slice(),
        std::slice::from_ref(&caller.name),
        "only actual caller should migrate"
    );
    if receipt {
        assert_eq!(
            receipts.len(),
            1,
            "complete pair needs one actual call receipt"
        );
    }
}

#[cfg(feature = "loan-observation-test-support")]
pub(in crate::ssa) use crate::ssa::loan_region_ssa_tests::parent_child_drop_dependency::products;

#[test]
fn temporary_receipt_drop_proof_only_visits_the_actual_return_edge_rows() {
    use crate::ssa::refine::temporary_receipt::{drop_lookup_work, observe};
    use std::fmt::Write;

    for count in [4, 8] {
        let mut text = String::from("package p\nfun inspect(a: String, b: String): Int = 1\n");
        text.push_str("fun main(): Unit { ");
        for k in 0..count {
            write!(text, "caller{k}(); ").unwrap();
        }
        text.push('}');

        let mut sources = SourceMap::new();
        let (main_source, main_file) =
            unit_lower_test_support::parsed(&mut sources, "p/main.ko", &text);
        let callers = (0..count)
            .map(|k| {
                let path = format!("p/caller{k}.ko");
                let code = format!(
                    "package p\nfun caller{k}(): Unit {{ inspect(\"left{k}\", \"right{k}\") }}"
                );
                let (source, file) = unit_lower_test_support::parsed(&mut sources, &path, &code);
                (path, source, file)
            })
            .collect::<Vec<_>>();
        let mut inputs = vec![SourceUnitInput::new(
            "root",
            "p/main.ko",
            main_source,
            &main_file,
        )];
        inputs.extend(
            callers
                .iter()
                .map(|(path, source, file)| SourceUnitInput::new("root", path, *source, file)),
        );
        let (environment, types) = standard_environments();
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let main = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|declaration| declaration.name() == "main")
            .expect("the fixture's only entry")
            .id();
        let callers = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|d| d.name().starts_with("caller"))
            .collect::<Vec<_>>();
        assert_eq!(callers.len(), count);
        assert!(
            callers.windows(2).all(|pair| {
                pair[0].root() == pair[1].root() && pair[0].source_unit() != pair[1].source_unit()
            }),
            "the source-unit qualifier must resolve a real local AST id collision"
        );
        let (
            (
                (
                    (((lowered, receipts), compared), indexed_loans, exact_loan_queries),
                    (indexed_ends, compared_ends),
                ),
                (indexed_contracts, compared_contracts),
            ),
            (indexed_regions, checked_regions),
        ) = drop_lookup_work::observe_region_index(|| {
            drop_lookup_work::observe_contract_index(|| {
                drop_lookup_work::observe_end_index(|| {
                    drop_lookup_work::observe_loan_index(|| {
                        drop_lookup_work::observe(|| {
                            observe(|| {
                                super::super::unit_lower::lower_scalar_unit_with_entry(
                                    &sources, &inputs, &names, &types, &typed, &owned, main,
                                )
                            })
                        })
                    })
                })
            })
        });
        let (program, _) = lowered.unwrap();
        assert_eq!(
            receipts.len(),
            count,
            "every source caller uses the production receipt"
        );
        assert_eq!(
            compared,
            4 * count,
            "2 exact questions over only 2 rows per return edge"
        );
        assert_eq!(
            indexed_loans,
            owned.ownership().loans().len(),
            "all published loans are indexed only once for the Unit"
        );
        assert_eq!(
            exact_loan_queries,
            6 * count,
            "one indexed identity per operand in route, plan discovery and plan validation"
        );
        assert_eq!(
            indexed_ends,
            owned.ownership().direct_call_loan_ends().len(),
            "one traversal of the Unit direct-end inventory"
        );
        assert_eq!(
            compared_ends,
            4 * count,
            "two exact end questions per return edge"
        );
        assert_eq!(
            indexed_contracts,
            owned.ownership().call_argument_contracts().len(),
            "one traversal of the Unit contract inventory"
        );
        assert_eq!(
            compared_contracts,
            4 * count,
            "test only the two ordered contract rows of the actual call"
        );
        assert_eq!(
            indexed_regions,
            owned
                .ownership()
                .loan_action_observations()
                .iter()
                .map(|observation| observation.regions().len())
                .sum::<usize>(),
            "scan the Unit region inventories only once"
        );
        assert_eq!(
            checked_regions, count,
            "validate only the actual caller's one protocol-1 region"
        );
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
    }
}
