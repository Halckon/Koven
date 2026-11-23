//! Runtime constructor and map callbacks are admitted only with their checked loans.
use super::*;
use lang_frontend::type_checking::ContainerConstructionKind;

#[test]
fn checked_runtime_callbacks_keep_their_source_and_operand_identity() {
    let fixture = Fixture::new(
        "package q\nfun helper(): Unit {
            val items = List<Int>(2, { n -> n + 1 })
            val map = mapOf<String, String>()
            val present = map.withValue(\"key\", { value -> println(value) })
        }",
        "package p\nimport q.helper\nfun entry(): Unit {
            val items = Array<Int>(2, { n -> n + 2 })
            val map = mapOf<String, String>()
            val present = map.withValue(\"key\", { value -> println(value) })
            helper()
        }",
    );
    let plan = fixture.plan();
    assert_eq!(plan, fixture.reversed_plan());
    let lanes = ["helper", "entry"].map(|name| {
        plan.iter()
            .find(|instance| instance.key().target() == fixture.target(name))
            .unwrap()
            .source_token()
    });
    let typed = fixture.typed.types();
    let loans = fixture.owned.ownership().loans();
    let constructions = typed
        .container_constructions()
        .iter()
        .filter(|descriptor| descriptor.kind() == ContainerConstructionKind::RuntimeLength);
    let maps = typed.map_with_values();
    assert_eq!(maps.len(), 2);
    assert_eq!(constructions.clone().count(), 2);

    let mut tokens = std::collections::BTreeSet::new();
    for (call, action) in constructions
        .map(|descriptor| (descriptor.expression(), None))
        .chain(
            maps.iter()
                .map(|descriptor| (descriptor.expression(), Some(descriptor.action()))),
        )
    {
        assert!(
            loans.iter().any(|loan| loan.call() == call
                && action.is_none_or(|argument| loan.argument() == argument))
        );
        let [(_, token, source)] = lanes
            .iter()
            .filter_map(|&source| {
                plan.callable_plan()
                    .runtime_callback(source, call)
                    .map(|token| (call, token, source))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("each callback belongs to exactly one caller: {call:?}");
        };
        assert!(tokens.insert(token));
        assert!(matches!(
            plan.callable_plan().callable(token),
            Some(CallableKey::Lambda { owner, expression })
                if *owner == source && expression.source_unit() == call.source_unit()
                    && action.is_none_or(|argument| *expression == argument)
        ));
    }
    assert_eq!(tokens.len(), 4);
}

#[test]
fn checked_runtime_callback_in_an_unreached_body_does_not_register_its_target() {
    let fixture = Fixture::new(
        "package q
fun used(n: Int): Int = n + 1
fun unused(n: Int): Int = n + 2
fun active(): Unit { val items = List<Int>(2, used) }
fun dormant(): Unit { val items = List<Int>(2, unused) }",
        "package p
import q.active
fun entry(): Unit { active() }",
    );
    let typed = fixture.typed.types();
    let callbacks = typed
        .container_constructions()
        .iter()
        .filter(|descriptor| descriptor.kind() == ContainerConstructionKind::RuntimeLength)
        .map(|descriptor| descriptor.expression())
        .collect::<Vec<_>>();
    assert_eq!(callbacks.len(), 2);
    let owned = fixture.owned.ownership();
    assert!(callbacks.iter().all(|&constructor| {
        owned.call_site_was_entered(constructor)
            && owned.loans().iter().any(|loan| loan.call() == constructor)
    }));

    let plan = fixture.plan();
    assert_eq!(plan, fixture.reversed_plan());
    assert_eq!(
        fixture.counts(&plan, &["active", "used", "dormant", "unused"]),
        [1, 1, 0, 0]
    );

    let source = |name| {
        plan.iter()
            .find(|instance| instance.key().target() == fixture.target(name))
            .unwrap()
            .source_token()
    };
    let active = source("active");
    let plans = plan.callable_plan();
    let [token] = callbacks
        .iter()
        .filter_map(|&constructor| plans.runtime_callback(active, constructor))
        .collect::<Vec<_>>()[..]
    else {
        panic!("only the reached constructor publishes a callback from this source");
    };
    assert_eq!(
        plans.callable(token),
        Some(&CallableKey::KnownFunction {
            function: source("used"),
        }),
    );
    assert!(callbacks.iter().all(|&constructor| {
        plans
            .runtime_callback(source("entry"), constructor)
            .is_none()
    }));
}
