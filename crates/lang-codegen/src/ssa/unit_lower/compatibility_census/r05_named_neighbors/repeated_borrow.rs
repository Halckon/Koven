//! R05-C original two independent Shared loan ends before actual owner Move.
use super::{Case, original};
use crate::ssa::{
    model::{EntityId, LoanKind, Operation, Origin, TerminatorKind},
    unit_lower::compatibility_census::named_output_middle::operations,
};
use lang_frontend::name_resolution::SymbolKind;

#[test]
#[ignore = "D10 R05-C original two short borrow calls and owner move"]
fn original_repeated_short_borrow_refines_exact_two_loan_ends_then_move() {
    let case = Case {
        name: "repeat-short-borrow",
        selector: "ordinary_named_class_short_borrow_then_move_preserves_the_same_actual_owner",
        replace: "inspect(n); sink(n)",
        replacement: "inspect(n); inspect(n); sink(n)",
        expected_bytes: 190,
        direct: &["inspect", "inspect", "sink"],
    };
    let text = original(&case);
    for analyze in [
        super::UnitSource::analyze_rooted,
        super::UnitSource::analyze,
    ] {
        let unit = analyze("p/main.ko", &text).unwrap();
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
        let key = (f.name.clone(), span.start(), span.end());
        assert_eq!(
            routes
                .iter()
                .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                .collect::<Vec<_>>(),
            ["refine"]
        );
        let target = |name| {
            let target_span = unit.declaration_span(unit.declaration(name, SymbolKind::Function));
            let [row] = module
                .functions
                .iter()
                .filter(|row| row.origin == Origin::Source(target_span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual source target")
            };
            row.id
        };
        let ops = operations(f);
        assert_eq!(ops.len(), 9);
        let block = &f.blocks[0];
        let [EntityId::Value(owner)] = block.parameters.as_slice() else {
            panic!("actual input owner")
        };
        let mut ended = Vec::new();
        let mut origins = Vec::new();
        for interval in [0, 4] {
            assert_eq!(
                ops[interval].operation,
                Operation::RootPlace { owner: *owner }
            );
            let [EntityId::Place(place)] = ops[interval].results.as_slice() else {
                panic!("actual owner place")
            };
            assert_eq!(
                ops[interval + 1].operation,
                Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared
                }
            );
            let [loan @ EntityId::Loan(loan_id)] = ops[interval + 1].results.as_slice() else {
                panic!("actual call loan")
            };
            assert!(
                matches!(&ops[interval+2].operation,Operation::DirectCall{callee,receiver:None,arguments} if *callee==target("inspect")&&arguments.as_slice()==[*loan])
            );
            assert_eq!(
                unit.sources().slice(ops[interval + 2].origin.span()),
                Ok("inspect(n)")
            );
            assert_eq!(
                ops[interval + 3].operation,
                Operation::BorrowEnd { loan: *loan_id }
            );
            ended.push(*loan_id);
            origins.push(ops[interval + 2].origin.span());
        }
        assert_ne!(ended[0], ended[1]);
        assert!(origins[0].end() < origins[1].start());
        assert!(
            matches!(&ops[8].operation,Operation::DirectCall{callee,receiver:None,arguments} if *callee==target("sink")&&arguments.as_slice()==[EntityId::Value(*owner)])
        );
        assert!(
            matches!(&block.terminator.as_ref().unwrap().kind,TerminatorKind::Return{values} if values.is_empty())
        );
    }
}
