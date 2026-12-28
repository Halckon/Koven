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
    assert_inspect_routes(&program.modules[0], caller, &routes, source, SOURCE, 2, 1);
    if receipt {
        assert_eq!(
            receipts.len(),
            1,
            "complete pair needs one actual call receipt"
        );
    }
}

/// D10-R01 migrated exactly two unused incoming Shared String formals
/// returning an authored Int literal. This is independent of the caller's
/// production temporary-loan receipt. Keep the old caller-only route for
/// other arities or Unit result, and authenticate the actual callee rather
/// than accepting an additional name in the observed route set.
pub(super) fn assert_inspect_routes(
    module: &Module,
    caller: &Function,
    routes: &[String],
    source: SourceId,
    text: &str,
    arity: usize,
    result_count: usize,
) {
    let (definition, run) = text.split_once('\n').expect("two exact authored functions");
    assert!(run.starts_with("fun run(): Unit { "));
    let [call] = caller
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::DirectCall { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual ordinary call in run")
    };
    let Operation::DirectCall {
        callee,
        receiver: None,
        arguments,
    } = &call.operation
    else {
        panic!("actual receiver-free inspect call")
    };
    let method = module.function(*callee).expect("real inspect target");
    assert_ne!(method.id, caller.id);
    assert!(matches!(caller.origin, Origin::Source(_)));
    assert!(matches!(method.origin, Origin::Source(_)));
    assert!(matches!(call.origin, Origin::Source(_)));
    assert_span(
        caller.origin.span(),
        source,
        (definition.len() + 1, text.len()),
    );
    assert_span(method.origin.span(), source, (0, definition.len()));
    let call_start = definition.len() + 1 + "fun run(): Unit { ".len();
    assert_span(
        call.origin.span(),
        source,
        (call_start, text.len() - " }".len()),
    );
    assert_eq!(arguments.len(), arity);
    assert_eq!(call.results.len(), result_count);

    if arity != 2 || result_count != 1 {
        assert_eq!(routes, std::slice::from_ref(&caller.name));
        return;
    }
    assert_eq!(definition, "fun inspect(a: String, b: String): Int = 1");
    assert_eq!(routes, &[method.name.clone(), caller.name.clone()]);
    assert!(method.receiver.is_none() && method.borrow_return.is_none());
    let [block] = method.blocks.as_slice() else {
        panic!("actual R01 literal worker has one block")
    };
    let [a @ EntityId::Loan(_), b @ EntityId::Loan(_)] = block.parameters.as_slice() else {
        panic!("two incoming Shared String formals")
    };
    assert_ne!(a, b);
    assert_eq!(method.loans.len(), 2);
    assert!(method.places.is_empty());
    assert_ne!(arguments[0], arguments[1]);
    for (parameter, argument) in [a, b].into_iter().zip(arguments) {
        let EntityId::Loan(argument_loan) = argument else {
            panic!("actual caller supplies one Shared loan per formal")
        };
        assert_ne!(parameter.function(), argument_loan.function());
        let ty = method.entity(*parameter).unwrap().ty;
        assert!(matches!(
            ty,
            EntityType::Loan { kind: LoanKind::Shared, target }
                if module.types[target.index()] == SsaTypeKind::StringOwner
        ));
        assert_eq!(caller.entity(*argument).unwrap().ty, ty);
    }
    let [literal] = method.instructions.as_slice() else {
        panic!("the exact callee emits only its scalar literal, no cleanup")
    };
    assert_eq!(block.instructions.as_slice(), [literal.id]);
    assert!(matches!(literal.origin, Origin::Source(_)));
    assert_span(
        literal.origin.span(),
        source,
        (definition.len() - 1, definition.len()),
    );
    assert_eq!(
        literal.operation,
        Operation::Constant(ScalarConstant::Integer(1))
    );
    let [EntityId::Value(value)] = literal.results.as_slice() else {
        panic!("one exact return value")
    };
    let EntityType::Value(int) = method.entity(EntityId::Value(*value)).unwrap().ty else {
        panic!("actual Copyable Int result")
    };
    assert_eq!(
        module.types[int.index()],
        SsaTypeKind::Integer {
            bits: 32,
            signed: true
        }
    );
    assert_eq!(method.return_types, [int]);
    assert_eq!(method.values.len(), 1);
    assert_eq!(
        block.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return {
            values: vec![*value]
        }
    );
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
