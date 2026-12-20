//! Presence observation must be tied to the actual Map tuple value loan.
use super::fixture::{Fixture, LOGICAL_PATH};
use lang_frontend::{
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{LoanKind, MapIterationComponent, check_compilation_unit_ownership},
    type_checking::{
        UnitExpressionId, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};

#[test]
fn nullable_map_tuple_value_comparison_uses_the_exact_shared_component() {
    const SOURCE: &str = r#"
fun scanMap(source: Map<Int, String?>, other: String?): Unit {
    for ((key, value) in source) {
        if (value == null) { println("null") } else { println("present") }
        if (!(null != value) || key == 1) { println("active slot") }
        if (false && null == value) { println("skipped") }
        if (other == null && key == 2) { println("unrelated binding") }
        while (null != other && key == 5) { break }
        while (null  == value && key == 6) { break }

        if (key != 99) {
            when {
                other != null && key == 100 -> println("unrelated selector")
                value != null -> println("selected value")
                else -> { continue }
            }
        }
    }
}
fun scanList(source: List<String?>): Unit {
    for (element in source) {
        if (element == null) { println("null") } else { println("present") }
    }
}
"#;
    let Fixture { sources, file, .. } = Fixture::new(SOURCE).expect("real source parses");
    let inputs = [SourceUnitInput::new(
        "root",
        LOGICAL_PATH,
        file.source_id(),
        &file,
    )];
    let (name_environment, type_environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
        .unwrap()
        .validate()
        .unwrap();
    let raw = check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
    assert!(
        complete_compilation_unit_types(&sources, &inputs, &names, &type_environment, &raw)
            .unwrap()
            .is_same_analysis(&raw)
    );
    let typed = raw.validate().unwrap();
    let [iteration] = typed.types().map_iterations() else {
        panic!("one authored Map tuple iteration");
    };
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .unwrap();
    assert!(owned.diagnostics().is_empty());
    assert!(owned.deferred().is_empty());
    let plan = owned.map_iteration(iteration.statement()).unwrap();
    assert_eq!(plan.descriptor(), iteration);
    let value = plan.loan(MapIterationComponent::Value);
    assert_eq!(value.kind(), LoanKind::Shared);
    assert_eq!(value.statement(), iteration.statement());
    assert_eq!(value.source(), iteration.source());
    assert_eq!(value.binding(), iteration.value_binding());
    assert_eq!(Some(value.origin()), plan.source());
    assert_ne!(
        value.binding(),
        plan.loan(MapIterationComponent::Key).binding()
    );

    let expression = |text| {
        let mut candidates = file
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| sources.slice(node.span()) == Ok(text));
        let id = candidates.next().expect("exact authored comparison").0;
        assert!(candidates.next().is_none());
        UnitExpressionId::new(iteration.source().source_unit(), id)
    };
    assert!(
        typed
            .types()
            .null_comparison(expression("element == null"))
            .is_none(),
        "this must not add ordinary List ForBinding to stable flow"
    );
    assert!(
        typed
            .types()
            .map_value_presence(expression("element == null"))
            .is_none()
    );
    let id = expression("value == null");
    assert!(typed.types().null_comparison(id).is_none());
    let (fact, statement) = typed
        .types()
        .map_value_presence(id)
        .expect("the current Shared Map value component permits a presence observation");
    assert_eq!(statement, iteration.statement());
    assert_eq!(fact.expression(), id);
    assert_eq!(fact.symbol(), value.binding());
    assert_eq!(fact.nullable_type(), iteration.value_type());
    assert!(!fact.non_null_when_true());
    let id = expression("null != value");
    let (fact, statement) = typed
        .types()
        .map_value_presence(id)
        .expect("a short-circuit branch leaf observes the same active Map component");
    assert_eq!(statement, iteration.statement());
    assert_eq!(fact.expression(), id);
    assert_eq!(fact.symbol(), value.binding());
    assert_eq!(fact.nullable_type(), iteration.value_type());
    assert!(fact.non_null_when_true());
    let id = expression("value != null");
    let (fact, statement) = typed
        .types()
        .map_value_presence(id)
        .expect("reached subjectless When arm selects the active Map value");
    assert_eq!(statement, iteration.statement());
    assert_eq!(fact.expression(), id);
    assert_eq!(fact.symbol(), value.binding());
    assert!(fact.non_null_when_true());
    let id = expression("null  == value");
    let (fact, statement) = typed
        .types()
        .map_value_presence(id)
        .expect("inner while header is evaluated within the live outer Map provider");
    assert_eq!(statement, iteration.statement());
    assert_eq!(fact.expression(), id);
    assert_eq!(fact.symbol(), value.binding());
    assert_eq!(fact.nullable_type(), iteration.value_type());
    assert!(!fact.non_null_when_true());
    for negative in [
        "other != null",
        "!(null != value) || key == 1",
        "other == null",
        "null == value",
        "null != other",
    ] {
        assert!(
            typed
                .types()
                .map_value_presence(expression(negative))
                .is_none(),
            "wrapped result, bypassed RHS, and distinct root must have no Map receipt: {negative}"
        );
    }
    assert!(
        typed
            .types()
            .non_null_uses()
            .iter()
            .all(|usage| usage.symbol() != value.binding()),
        "presence-only is not general narrowing"
    );
}
