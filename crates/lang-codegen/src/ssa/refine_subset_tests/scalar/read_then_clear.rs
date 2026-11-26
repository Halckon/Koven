pub(super) fn check_read_then_clear_frontend_facts(source: &str) {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::{
        ownership_checking::{
            LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget, UnitNullableWhenUseKind,
        },
        type_checking::UnitExpressionId,
    };
    let unit = UnitSource::analyze("nullable-read-then-clear.ko", source).unwrap();
    let (typed, owned) = (unit.types(), unit.ownership());
    let [plan] = owned.nullable_whens() else {
        panic!("one source When")
    };
    let descriptor = plan.descriptor();
    let root = descriptor.stable_symbol().unwrap();
    let span = |id: UnitExpressionId| {
        unit.parsed()
            .ast()
            .expressions()
            .get(id.expression())
            .unwrap()
            .span()
    };
    let text = |id| unit.sources().slice(span(id)).unwrap();
    let expression = |start, spelling| {
        let mut ids = unit
            .parsed()
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| {
                node.span().start() == start
                    && unit.sources().slice(node.span()).unwrap() == spelling
            });
        let (id, _) = ids.next().expect("exact source expression");
        assert!(ids.next().is_none());
        UnitExpressionId::new(descriptor.expression().source_unit(), id)
    };

    let [observed] = plan.uses() else {
        panic!("one old-payload observe contract: {:?}", plan.uses())
    };
    assert_eq!(observed.kind(), UnitNullableWhenUseKind::Observe);
    assert_eq!(text(observed.call()), "observe(x)");
    assert_eq!(text(observed.argument()), "x");
    let loan = observed.loan().unwrap();
    assert_eq!(loan.kind(), LoanKind::Shared);
    assert!(
        matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == root)
    );
    let returned = UnitDropPoint::CallReturn(observed.call());
    let ends = owned
        .direct_call_loan_ends()
        .iter()
        .filter(|end| end.loan() == loan)
        .collect::<Vec<_>>();
    let [end] = ends.as_slice() else {
        panic!("one real end of the exact observation loan: {ends:?}")
    };
    assert_eq!(end.point(), returned);

    let assignment = typed
        .assignment(expression(source.find("x = null").unwrap(), "x = null"))
        .unwrap();
    assert!(assignment.falls_through());
    assert_eq!(assignment.target_type(), descriptor.nullable_type());
    assert_eq!(text(assignment.value()), "null");
    let read = observed.witness();
    let write = typed
        .nullable_when_use(assignment.target())
        .expect("typed write identity");
    assert_ne!(read.reference(), write.reference());
    assert_eq!(write.reference(), assignment.target());
    assert_eq!(write.control(), read.control());
    assert_eq!(write.subject(), read.subject());
    assert_eq!(write.entry_index(), read.entry_index());
    assert_eq!(write.body(), read.body());
    assert_eq!(write.symbol(), root);
    assert_eq!(write.source_generation(), read.source_generation());
    assert_eq!(
        Some(write.source_generation()),
        descriptor.source_generation()
    );
    assert!(span(observed.call()).end() < span(assignment.expression()).start());

    // The planner publishes the old value's origin and per-path retirement points,
    // not a generation on the drop. At call return its index must follow the
    // matching loan end in the loop-free ordinary drop projection.
    let first_old_origin = source.find("var x").unwrap() + "var ".len();
    let old = |drop: &&lang_frontend::ownership_checking::UnitDropFact| {
        drop.target() == UnitDropTarget::Named(root)
            && drop.value_origin().start() == first_old_origin
            && unit.sources().slice(drop.value_origin()).unwrap() == "x"
    };
    let old_drops = owned.drops().iter().filter(old).collect::<Vec<_>>();
    assert_eq!(
        old_drops.len(),
        2,
        "only the two actual original-When paths: {old_drops:?}"
    );
    assert!(old_drops.iter().any(|drop| drop.point()
        == UnitDropPoint::BranchExit {
            control: descriptor.expression(),
            branch: 0,
        }));
    let at_return = owned
        .drops()
        .iter()
        .filter(|drop| drop.point() == returned)
        .collect::<Vec<_>>();
    let old_at_return = at_return
        .iter()
        .position(|drop| old(drop))
        .expect("old owner has a real CallReturn drop");
    assert!(
        end.preceding_drops() <= old_at_return,
        "observe loan must end before the old owner is released"
    );

    let fresh_call = source.rfind("observe(x)").unwrap();
    assert!(span(assignment.expression()).end() < fresh_call);
    let fresh = expression(fresh_call + "observe(".len(), "x");
    assert_eq!(typed.expression_type(fresh), Some(descriptor.inner_type()));
    assert!(typed.nullable_when_use(fresh).is_none());
    assert!(owned.nullable_when_use(fresh).is_none());
}

#[test]
fn mixed_nullable_read_before_clear_retains_compatibility_container_operations() {
    use super::{MIXED_NULLABLE_REPLACEMENT_SOURCE, assert_mixed_container_operations};

    let source = MIXED_NULLABLE_REPLACEMENT_SOURCE.replace(
        "            x = replacement\n            if (((x) != null)) { observe((x)) }",
        "            observe(x)\n            x = null",
    );
    assert_ne!(source, MIXED_NULLABLE_REPLACEMENT_SOURCE);
    let (result, routes) = super::super::routing::routes_from_entry(&source, "main");
    let program = result.expect("mixed read-before-clear source lowers");
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .expect("the mixed caller is emitted");
    assert!(!routes.contains(&function.name), "{routes:?}");
    assert_mixed_container_operations(function);
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let output =
        crate::native_tests::emit_link_and_run("mixed-read-before-clear.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"map-empty\nlist-two\nnode\nmap-empty\nlist-two\nnode\nmap-empty\nlist-two\n",
    );
}
