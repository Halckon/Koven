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
        let declaration = declaration(&fixture.names, name);
        let target = UnitCallableTarget::Declaration(declaration);
        let token = plan
            .iter()
            .find(|instance| instance.key().target() == target)
            .unwrap()
            .source_token();
        let source =
            fixture.names.names().index().declarations()[declaration.index()].source_unit();
        (source, token)
    });
    assert_ne!(lanes[0].0, lanes[1].0);
    assert_ne!(lanes[0].1, lanes[1].1);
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
        let [(unit_a, token_a), (unit_b, token_b)] = lanes;
        let (owner, other) = match call.source_unit() {
            unit if unit == unit_a => (token_a, token_b),
            unit if unit == unit_b => (token_b, token_a),
            unit => panic!("unexpected callback source {unit:?} for {call:?}"),
        };
        let token = plan
            .callable_plan()
            .runtime_callback(owner, call)
            .unwrap_or_else(|| panic!("declaring caller {owner:?} must own {call:?}"));
        assert_eq!(
            plan.callable_plan().runtime_callback(other, call),
            None,
            "the other caller must not own {call:?}"
        );
        assert!(tokens.insert(token));
        assert!(matches!(
            plan.callable_plan().callable(token),
            Some(CallableKey::Lambda { owner: expected_owner, expression })
                if *expected_owner == owner && expression.source_unit() == call.source_unit()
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

#[test]
fn runtime_callback_from_one_generic_body_keeps_distinct_concrete_callers() {
    let fixture = Fixture::new(
        "package q
fun <T> relay(value: T): Unit { val items = List<Int>(2, { n -> n + 1 }) }",
        "package p
import q.relay
fun entry(): Unit { relay<Int>(1); relay<Boolean>(true) }",
    );
    let constructions = fixture
        .typed
        .types()
        .container_constructions()
        .iter()
        .filter(|descriptor| descriptor.kind() == ContainerConstructionKind::RuntimeLength)
        .collect::<Vec<_>>();
    let [constructor] = constructions.as_slice() else {
        panic!("one checked constructor expression in the generic body");
    };
    let call = constructor.expression();
    let owned = fixture.owned.ownership();
    let node = fixture
        .provider
        .ast()
        .expressions()
        .get(call.expression())
        .unwrap();
    let lang_frontend::parser::Expression::Call { arguments, .. } = node.payload() else {
        panic!("the checked construction originates at a real call");
    };
    let [_, initializer] = arguments.as_slice() else {
        panic!("the constructor has length and initializer operands");
    };
    let initializer = UnitExpressionId::new(call.source_unit(), initializer.value);
    let loans = owned
        .loans()
        .iter()
        .filter(|loan| loan.call() == call && loan.argument() == initializer)
        .collect::<Vec<_>>();
    let [_] = loans.as_slice() else {
        panic!(
            "one real loan of this initializer; all call loans: {:?}",
            owned.loans()
        );
    };
    let UnitCallableOrigin::Lambda(expression) =
        owned.callable_origin(initializer).unwrap().origin()
    else {
        panic!("the actual loan is of the source lambda");
    };

    let plan = fixture.plan();
    assert_eq!(plan, fixture.reversed_plan());
    let target = fixture.target("relay");
    let routes = plan
        .iter()
        .filter(|instance| instance.key().target() == target)
        .map(|instance| instance.source_token())
        .collect::<Vec<_>>();
    let [first, second] = routes.as_slice() else {
        panic!("two concrete instantiations of one declaration");
    };
    assert_ne!(first, second);
    let callables = plan.callable_plan();
    let tokens = [*first, *second].map(|owner| {
        let token = callables.runtime_callback(owner, call).unwrap();
        assert_eq!(
            callables.callable(token),
            Some(&CallableKey::Lambda { owner, expression }),
        );
        token
    });
    assert_ne!(
        tokens[0], tokens[1],
        "one syntax ID must not merge two callback owners"
    );
    let entry = plan
        .iter()
        .find(|instance| instance.key().target() == fixture.target("entry"))
        .unwrap();
    assert!(
        callables
            .runtime_callback(entry.source_token(), call)
            .is_none()
    );
}
