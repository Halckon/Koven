//! R05-A original short Borrow, one literal output, then owned return.
use super::{Case, original};
use crate::ssa::{
    model::{EntityId, LoanKind, Operation, Origin, TerminatorKind},
    unit_lower::compatibility_census::named_output_middle::{operations, print_interval},
};
use lang_frontend::name_resolution::SymbolKind;

#[test]
#[ignore = "D10 R05-A exact original physical Refine"]
fn original_borrow_output_own_return_refines_exact_owner_and_return() {
    let case = Case {
        name: "borrow-output-own-return",
        selector: "ordinary_named_class_ends_short_borrow_then_returns_the_actual_owning_call_result",
        replace: "inspect(n); return",
        replacement: r#"inspect(n); println("between"); return"#,
        expected_bytes: 212,
        direct: &["inspect", "through"],
    };
    let source = original(&case);
    for analyze in [
        super::UnitSource::analyze_rooted,
        super::UnitSource::analyze,
    ] {
        let unit = analyze("p/main.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let decl = unit.declaration("f", SymbolKind::Function);
        let span = unit.declaration_span(decl);
        let (lowered, routes) = super::observe(|| unit.lower_entry(decl));
        let (program, entry) = lowered.unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let f = module.function(entry).unwrap();
        assert_eq!(f.origin, Origin::Source(span));
        let target = |name| {
            let origin = unit.declaration_span(unit.declaration(name, SymbolKind::Function));
            let [row] = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(origin))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual source target")
            };
            row.id
        };
        let key = (f.name.clone(), span.start(), span.end());
        let completed = routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect::<Vec<_>>();
        assert_eq!(completed, ["refine"]);
        let block = &f.blocks[0];
        let [EntityId::Value(owner)] = block.parameters.as_slice() else {
            panic!("actual owning input")
        };
        let ops = operations(f);
        assert_eq!(ops.len(), 11);
        assert_eq!(ops[0].operation, Operation::RootPlace { owner: *owner });
        let [EntityId::Place(place)] = ops[0].results.as_slice() else {
            panic!("actual input place")
        };
        assert_eq!(
            ops[1].operation,
            Operation::BorrowBegin {
                place: *place,
                kind: LoanKind::Shared
            }
        );
        let [loan @ EntityId::Loan(loan_id)] = ops[1].results.as_slice() else {
            panic!("actual input loan")
        };
        assert!(
            matches!(&ops[2].operation,Operation::DirectCall{callee,receiver:None,arguments} if *callee==target("inspect")&&arguments.as_slice()==[*loan])
        );
        assert_eq!(ops[3].operation, Operation::BorrowEnd { loan: *loan_id });
        assert_eq!(print_interval(&unit, &ops), (4, 9));
        assert!(matches!(&ops[4].results[..],[EntityId::Value(v)] if *v!=*owner));
        assert!(
            matches!(&ops[10].operation,Operation::DirectCall{callee,receiver:None,arguments} if *callee==target("through")&&arguments.as_slice()==[EntityId::Value(*owner)])
        );
        let [EntityId::Value(returned)] = ops[10].results.as_slice() else {
            panic!("actual distinct call result")
        };
        assert_ne!(returned, owner);
        assert!(
            matches!(&block.terminator.as_ref().unwrap().kind,TerminatorKind::Return{values} if values.as_slice()==[*returned])
        );
    }
}

#[test]
fn r05_a_does_not_admit_other_effect_or_return_source() {
    // Source-only neighboring legal or rejected cases; existing valid family
    // assertions are not relabeled if some other ordinary family accepts one.
    let case = Case {
        name: "borrow-output-own-return",
        selector: "ordinary_named_class_ends_short_borrow_then_returns_the_actual_owning_call_result",
        replace: "inspect(n); return",
        replacement: r#"inspect(n); println("between"); return"#,
        expected_bytes: 212,
        direct: &["inspect", "through"],
    };
    let source = original(&case);
    // Real double move remains rejected, not hidden by an admitted middle.
    let illegal = source.replace("return through(n)", "through(n); return through(n)");
    let Err(rejected) = super::UnitSource::analyze("p/main.ko", &illegal) else {
        panic!("double move must fail")
    };
    assert!(
        rejected
            .report
            .diagnostics
            .iter()
            .any(|(_, d)| d.code().to_string() == "L0131")
    );
}
