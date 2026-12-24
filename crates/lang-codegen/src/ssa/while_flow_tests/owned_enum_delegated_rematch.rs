//! SPEC-driven behavior and separate E3 actual-Unit routing assertion for the
//! original root-typed Borrow call after a successful active-case match.
use super::verify_program;
use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::{
        model::{EntityId, LoanKind, Operation},
        refine::observe_routing,
    },
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoanTarget},
    type_checking::{ParameterMode, UnitTypeKind},
};

#[test]
fn retained_active_enum_case_borrow_formal_uses_same_live_root_and_ends_before_drop() {
    const CLI_CASE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/project_cli/enum_case_borrow.rs"
    ));
    let fixture = CLI_CASE
        .split_once("fn retained_active_enum_case_can_be_passed_to_root_borrow_formal() {")
        .unwrap()
        .1;
    let authored = |declaration: &str| {
        fixture
            .split_once(declaration)
            .unwrap()
            .1
            .split_once("\"#;")
            .unwrap()
            .0
    };
    let types = authored("const TYPES: &str = r#\"");
    let main = authored("const MAIN: &str = r#\"");
    let report = authored("const REPORT: &str = r#\"");
    let text = format!("{types}\n{main}\n{report}");
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("enum-delegated-rematch.ko", &text)
        } else {
            UnitSource::analyze("enum-delegated-rematch.ko", &text)
        }
        .unwrap();
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text.as_str())
        );
        let rendered = |id: lang_frontend::type_checking::UnitExpressionId| {
            unit.sources()
                .slice(
                    unit.parsed()
                        .ast()
                        .expressions()
                        .get(id.expression())
                        .unwrap()
                        .span(),
                )
                .unwrap()
        };
        let [end] = unit
            .ownership()
            .direct_call_loan_ends()
            .iter()
            .filter(|end| rendered(end.loan().call()) == "report(m)")
            .collect::<Vec<_>>()[..]
        else {
            panic!("the actual ordinary call's normal LoanEnd")
        };
        let loan = end.loan();
        assert_eq!(rendered(loan.argument()), "m");
        assert_eq!(
            loan.kind(),
            lang_frontend::ownership_checking::LoanKind::Shared
        );
        let UnitLoanTarget::Place(place) = loan.target() else {
            panic!("the real named root")
        };
        assert!(place.is_root());
        let symbol = place.root();
        assert!(
            unit.ownership()
                .formed_owned_locals()
                .binary_search(&symbol)
                .is_ok()
        );
        let typed = unit.types();
        let case_ty = typed.expression_type(loan.argument()).unwrap();
        let Some(UnitTypeKind::EnumCase { root, .. }) = typed.types().get(case_ty) else {
            panic!("surviving active-case flow type")
        };
        assert_eq!(typed.symbol_type(symbol), Some(*root));
        let descriptor = typed.call(loan.call()).unwrap();
        let [formal] = descriptor.arguments() else {
            panic!("one ordinary formal")
        };
        assert_eq!(formal.mode(), ParameterMode::Borrow);
        assert_eq!(formal.parameter_type(), *root);
        assert_eq!(end.point(), UnitDropPoint::CallReturn(loan.call()));
        let [drop] = unit
            .ownership()
            .drops()
            .iter()
            .filter(|row| row.point() == end.point())
            .collect::<Vec<_>>()[..]
        else {
            panic!("one caller drop at the same return boundary")
        };
        assert_eq!(drop.target(), UnitDropTarget::Named(symbol));
        assert_eq!(unit.sources().slice(drop.value_origin()), Ok("m"));
        // This is an E3 implementation target, not a statement that Guide mandates
        // the name of the lowering route or that Project route was observed.
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) =
            lowered.expect("the narrowed owner may be borrowed as its public root");
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let f = module.function(entry).unwrap();
        let report = module
            .functions
            .iter()
            .find(|f| f.name.contains(".report."))
            .expect("ordinary report worker");
        assert!(
            routes.contains(&f.name) && routes.contains(&report.name),
            "{routes:?}"
        );
        let [call] = f
            .instructions
            .iter()
            .filter(
                |i| matches!(i.operation, Operation::DirectCall {callee,..} if callee == report.id),
            )
            .collect::<Vec<_>>()[..]
        else {
            panic!("one ordinary report dispatch")
        };
        let Operation::DirectCall {
            arguments,
            receiver: None,
            ..
        } = &call.operation
        else {
            unreachable!()
        };
        let [EntityId::Loan(loan)] = arguments.as_slice() else {
            panic!("borrowed root ABI, never a new owner")
        };
        let rows = f
            .block(call.block)
            .unwrap()
            .instructions
            .iter()
            .map(|&id| f.instruction(id).unwrap())
            .collect::<Vec<_>>();
        let at = |row: &crate::ssa::model::Instruction| {
            rows.iter().position(|i| i.id == row.id).unwrap()
        };
        let begin = rows
            .iter()
            .find(|i| i.results.as_slice() == [EntityId::Loan(*loan)])
            .unwrap();
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            panic!("real shared root loan")
        };
        let root_place = rows
            .iter()
            .find(|i| i.results.as_slice() == [EntityId::Place(place)])
            .unwrap();
        let Operation::RootPlace { owner } = root_place.operation else {
            panic!("existing named owner place")
        };
        let end = rows
            .iter()
            .find(|i| i.operation == Operation::BorrowEnd { loan: *loan })
            .unwrap();
        let release = rows
            .iter()
            .find(|i| {
                i.operation == Operation::Drop { owner } && i.origin.span() == drop.value_origin()
            })
            .unwrap();
        assert!(
            at(root_place) < at(begin)
                && at(begin) < at(call)
                && at(call) < at(end)
                && at(end) < at(release)
        );
        assert!(
            !f.instructions
                .iter()
                .any(|i| matches!(i.operation, Operation::TaggedTake { .. }))
        );
    }
}
