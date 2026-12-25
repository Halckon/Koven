use super::*;

#[test]
fn element_and_rc_payload_borrows_publish_owner_qualified_places() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\nfun read(number: Int): Unit {}",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\n\
         fun use(numbers: List<Int>, owner: Rc<Int>): Unit {\n\
             val element = p.read(numbers[0])\n\
             val payload = p.read(owner.value)\n\
             val retained = owner.share()\n\
         }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let ownership =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("unit ownership product");

    assert!(ownership.diagnostics().is_empty());
    assert_eq!(ownership.loans().len(), 2);
    assert_eq!(ownership.rc_effects().len(), 2);
    assert_eq!(
        ownership
            .rc_effects()
            .iter()
            .map(|effect| effect.kind())
            .collect::<Vec<_>>(),
        [
            RcOwnershipEffectKind::BorrowPayload,
            RcOwnershipEffectKind::Retain,
        ]
    );
    let consumer_unit = source_unit(&names, consumer_source);
    let UnitLoanTarget::Place(element) = ownership.loans()[0].target() else {
        panic!("element borrow must use a place");
    };
    assert_eq!(
        element.root(),
        symbol_named(&ownership, &names, consumer_unit, "numbers")
    );
    assert!(element.element().is_some());
    let UnitLoanTarget::Place(payload_owner) = ownership.loans()[1].target() else {
        panic!("Rc payload borrow must retain the owner place");
    };
    assert_eq!(
        payload_owner.root(),
        symbol_named(&ownership, &names, consumer_unit, "owner")
    );

    let reversed_inputs = [inputs[1], inputs[0]];
    let reversed_names = validated_names(&sources, &reversed_inputs, &name_environment);
    let reversed_typed = validated_types(
        &sources,
        &reversed_inputs,
        &reversed_names,
        &type_environment,
    );
    let reversed = check_compilation_unit_ownership(
        &sources,
        &reversed_inputs,
        &reversed_names,
        &type_environment,
        &reversed_typed,
    )
    .expect("reversed unit ownership product");
    assert_eq!(ownership.rc_effects(), reversed.rc_effects());
}

#[test]
fn local_var_and_temporary_rc_payload_are_valid_loan_targets() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         fun mutate(inout message: String): Unit {}\n\
         fun read(number: Int): Unit {}",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\n\
         fun use(own input: String): Unit {\n\
             var local = input\n\
             val changed = p.mutate(&local)\n\
             val read = p.read(Rc(1).value)\n\
         }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let ownership =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("unit ownership product");

    assert!(ownership.diagnostics().is_empty());
    assert_eq!(ownership.loans().len(), 2);
    assert!(matches!(
        ownership.loans()[1].target(),
        UnitLoanTarget::Temporary(_)
    ));
}

#[test]
fn move_only_container_element_value_delivery_reports_l0136() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         class Resource {}\n\
         fun consume(own resource: Resource): Unit {}",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\n\
         import p.Resource\n\
         fun use(own resources: MutableList<Resource>): Unit { p.consume(resources[0]) }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let ownership =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("recovery ownership product");

    assert_eq!(ownership.diagnostics().len(), 1);
    assert_eq!(ownership.diagnostics()[0].code().to_string(), "L0136");
    assert!(ownership.loans().is_empty());
    assert!(ownership.value_deliveries().is_empty());
}

#[test]
fn element_move_conflict_precedes_container_element_move_diagnostic() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         class Resource {}\n\
         fun conflict(first: Resource, own second: Resource): Unit {}",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\n\
         import p.Resource\n\
         fun use(own resources: MutableList<Resource>): Unit {\n\
             p.conflict(resources[0], resources[0])\n\
         }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let ownership =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("recovery ownership product");

    assert_eq!(ownership.diagnostics().len(), 1);
    assert_eq!(ownership.diagnostics()[0].code().to_string(), "L0135");
    assert!(ownership.loans().is_empty());
    assert!(ownership.value_deliveries().is_empty());
}

#[test]
fn temporary_rc_payload_publishes_borrow_effect_and_temporary_loan() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\nfun read(number: Int): Unit {}",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nfun use(): Unit { val read = p.read(Rc(1).value) }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let ownership =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("unit ownership product");

    assert!(ownership.diagnostics().is_empty());
    assert_eq!(ownership.rc_effects().len(), 1);
    assert_eq!(
        ownership.rc_effects()[0].kind(),
        RcOwnershipEffectKind::BorrowPayload
    );
    assert!(matches!(
        ownership.loans()[0].target(),
        UnitLoanTarget::Temporary(_)
    ));
}

#[test]
fn rc_payload_field_reads_share_the_rc_root_across_sources() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\nclass Leaf(val name: String)\nfun read(name: String): Unit {}",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\nimport p.Leaf\n\
         fun inspect(borrow owner: Rc<Leaf>): Unit { p.read((owner.value).name) }\n\
         fun temporary(): Unit { p.read(Rc(Leaf(\"leaf\")).value.name) }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let ownership =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("nested Rc projections produce ordinary unit ownership facts");
    assert!(ownership.diagnostics().is_empty());

    let consumer_unit = source_unit(&names, consumer_source);
    let owner = symbol_named(&ownership, &names, consumer_unit, "owner");
    let [named, temporary] = ownership.loans() else {
        panic!("expected one call loan for each read");
    };
    assert_eq!(named.kind(), LoanKind::Shared);
    let UnitLoanTarget::Place(place) = named.target() else {
        panic!("named projection must borrow its Rc root");
    };
    assert_eq!(place.root(), owner);
    assert!(place.fields().is_empty());
    assert_eq!(temporary.kind(), LoanKind::Shared);
    let UnitLoanTarget::Temporary(root) = temporary.target() else {
        panic!("temporary projection must borrow its Rc temporary");
    };
    assert_eq!(root.source_unit(), consumer_unit);
    let span = consumer
        .ast()
        .expressions()
        .get(root.expression())
        .unwrap()
        .span();
    assert_eq!(sources.slice(span), Ok("Rc(Leaf(\"leaf\"))"));
}

#[test]
fn rc_move_errors_clear_all_executable_unit_facts() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         class Resource(var name: String)\n\
         fun consume(own resource: Resource): Unit {}\n\
         fun consume_name(own name: String): Unit {}",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\n\
         import p.Resource\n\
         fun extract(own owner: Rc<Resource>): Unit { p.consume(owner.value) }\n\
         fun extract_field(own owner: Rc<Resource>): Unit { p.consume_name((owner.value).name) }\n\
         fun bind_field(own owner: Rc<Resource>): Unit { val stolen = (owner.value).name }\n\
         fun return_field(own owner: Rc<Resource>): String { return (owner.value).name }\n\
         fun assign_field(own owner: Rc<Resource>): Unit { owner.value.name = \"new\".clone() }\n\
         fun reuse(own owner: Rc<Int>): Unit {\n\
             val moved = owner\n\
             val retained = owner.share()\n\
         }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let ownership =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("recovery ownership product");

    assert_eq!(
        ownership
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0132", "L0132", "L0132", "L0132", "L0134", "L0131"]
    );
    assert!(ownership.diagnostics()[0].details().iter().any(|detail| {
        matches!(
            detail,
            DiagnosticDetail::Label(label)
                if label.message() == "selected parameter declared here"
        )
    }));
    assert!(ownership.loans().is_empty());
    assert!(ownership.value_deliveries().is_empty());
    assert!(ownership.rc_effects().is_empty());
}

#[test]
fn mutable_list_add_publishes_inout_loan_and_value_delivery() {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         class Resource { deinit() {} }\n\
         fun consume(own item: Resource): Unit {}",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        "package q\n\
         import p.Resource\n\
         fun run(own item: Resource): Unit {\n\
             var list = mutableListOf<Resource>()\n\
             list.add(item)\n\
             p.consume(item)\n\
         }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let ownership =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("recovery ownership product");

    assert_eq!(
        ownership
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0131"]
    );
}

#[test]
fn rc_short_circuit_call_publishes_ordered_conditional_cleanup() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "consumer.ko",
        r#"
class Left(val yes: Boolean) { deinit() {} }
class Right(val yes: Boolean) { deinit() {} }
fun sink(own yes: Boolean): Unit {}
fun run(flag: Boolean): Unit {
    sink(Rc(Left(flag)).value.yes && Rc(Right(true)).value.yes)
}
"#,
    );
    let inputs = [SourceUnitInput::new("root", "consumer.ko", source, &file)];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let ownership =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("unit ownership product");
    assert!(ownership.diagnostics().is_empty());
    let unit = source_unit(&names, source);
    let call = "sink(Rc(Left(flag)).value.yes && Rc(Right(true)).value.yes)";
    let cleanup = ownership
        .drops()
        .iter()
        .filter_map(|fact| {
            let UnitDropTarget::Temporary(owner) = fact.target() else {
                return None;
            };
            let UnitDropPoint::CallReturn(site) = fact.point() else {
                return None;
            };
            let span = file
                .ast()
                .expressions()
                .get(site.expression())
                .unwrap()
                .span();
            (sources.slice(span) == Ok(call)).then(|| {
                assert_eq!(owner.source_unit(), unit);
                assert_eq!(site.source_unit(), unit);
                let origin = file
                    .ast()
                    .expressions()
                    .get(owner.expression())
                    .unwrap()
                    .span();
                (
                    sources.slice(origin).unwrap(),
                    fact.is_conditional_temporary(),
                )
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(
        cleanup,
        [("Rc(Right(true))", true), ("Rc(Left(flag))", false)]
    );
}

#[test]
fn nested_rc_payload_borrow_keeps_the_outer_owner_as_its_root() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "nested-rc.ko",
        r#"
class Leaf(val name: String)
fun inspect(borrow leaf: Leaf): Unit {}
fun named(borrow outer: Rc<Rc<Leaf>>): Unit { inspect((outer.value).value) }
fun temporary(): Unit { inspect(Rc(Rc(Leaf("payload"))).value.value) }
"#,
    );
    let inputs = [SourceUnitInput::new("root", "nested-rc.ko", source, &file)];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let ownership =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("nested Rc produces valid unit facts");
    assert!(ownership.diagnostics().is_empty());
    assert_eq!(ownership.rc_effects().len(), 4);
    let unit = source_unit(&names, source);
    let outer = symbol_named(&ownership, &names, unit, "outer");
    let [named, temporary] = ownership.loans() else {
        panic!("one shared loan for each external borrow");
    };
    let UnitLoanTarget::Place(place) = named.target() else {
        panic!("the named nested payload keeps its outer place");
    };
    assert_eq!(place.root(), outer);
    let UnitLoanTarget::Temporary(root) = temporary.target() else {
        panic!("the temporary nested payload keeps its outer temporary");
    };
    assert_eq!(root.source_unit(), unit);
    let span = file
        .ast()
        .expressions()
        .get(root.expression())
        .unwrap()
        .span();
    assert_eq!(sources.slice(span), Ok("Rc(Rc(Leaf(\"payload\")))"));
    assert!(ownership.drops().iter().any(|drop| {
        drop.point() == UnitDropPoint::CallReturn(temporary.call())
            && drop.target() == UnitDropTarget::Temporary(*root)
    }));
}

#[test]
fn box_payload_calls_keep_the_backing_named_or_temporary_owner() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "box-payload.ko",
        "value class Message(val body: String) { fun inspect(): Unit {} }\n\
         class Holder(val carrier: Box<Message>)\n\
         value class Counter(val item: Int) { own fun finish(): Unit {} }\n\
         fun inspect(message: Message): Unit {}\n\
         fun use(own owner: Holder): Unit {\n\
             inspect((owner.carrier.value))\n\
             inspect(Box(Message(\"temporary\")).value)\n\
             owner.carrier.value.inspect()\n\
             Box(Message(\"receiver temporary\")).value.inspect()\n\
             Box(Counter(7)).value.finish()\n\
         }",
    );
    let inputs = [SourceUnitInput::new(
        "root",
        "box-payload.ko",
        source,
        &file,
    )];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("Box payload borrow ownership");

    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let [named, temporary] = owned.loans() else {
        panic!("expected two actual shared calls: {:?}", owned.loans());
    };
    let UnitLoanTarget::Place(place) = named.target() else {
        panic!("named payload has the Box backing place");
    };
    assert_eq!(
        place.root(),
        symbol_named(&owned, &names, source_unit(&names, source), "owner")
    );
    assert_eq!(place.fields().len(), 1);
    let UnitLoanTarget::Temporary(box_constructor) = temporary.target() else {
        panic!("the temporary Box, not its payload projection, owns the value");
    };
    assert_eq!(
        sources
            .slice(
                file.ast()
                    .expressions()
                    .get(box_constructor.expression())
                    .unwrap()
                    .span()
            )
            .unwrap(),
        "Box(Message(\"temporary\"))",
    );
    assert!(owned.drops().iter().any(|drop| {
        drop.point() == UnitDropPoint::CallReturn(temporary.call())
            && drop.target() == UnitDropTarget::Temporary(*box_constructor)
    }));
    let [named_receiver, temporary_receiver, copy_receiver] = owned.receiver_facts() else {
        panic!(
            "expected ordinary member receiver facts: {:?}",
            owned.receiver_facts()
        );
    };
    assert_eq!(named_receiver.kind(), UnitReceiverOwnershipKind::SharedLoan);
    assert_eq!(
        named_receiver.target(),
        &UnitReceiverOwnershipTarget::Place(place.clone())
    );
    assert_eq!(
        temporary_receiver.kind(),
        UnitReceiverOwnershipKind::SharedLoan
    );
    let UnitReceiverOwnershipTarget::Temporary(temporary_box) = temporary_receiver.target() else {
        panic!("ordinary member receiver must keep its actual temporary Box");
    };
    assert_eq!(
        sources.slice(
            file.ast()
                .expressions()
                .get(temporary_box.expression())
                .unwrap()
                .span()
        ),
        Ok("Box(Message(\"receiver temporary\"))")
    );
    assert!(owned.drops().iter().any(|drop| {
        drop.point() == UnitDropPoint::CallReturn(temporary_receiver.call())
            && drop.target() == UnitDropTarget::Temporary(*temporary_box)
    }));
    assert_eq!(copy_receiver.kind(), UnitReceiverOwnershipKind::Copy);
    let UnitReceiverOwnershipTarget::Temporary(copy_box) = copy_receiver.target() else {
        panic!("the boxed Copyable operand is read from the actual temporary");
    };
    let UnitCallReceiverOrigin::Expression(copy_payload) = copy_receiver.source() else {
        panic!("the copied value is the explicit payload projection");
    };
    assert_eq!(
        typed.types().box_value_receiver(copy_payload),
        Some(*copy_box)
    );
    assert!(owned.drops().iter().any(|drop| {
        drop.point() == UnitDropPoint::AfterExpression(copy_payload)
            && drop.target() == UnitDropTarget::Temporary(*copy_box)
    }));
    assert!(owned.rc_effects().is_empty());
    assert!(owned.validate().is_ok());
}

#[test]
fn box_unbox_transfers_named_and_temporary_receivers_and_owns_the_payload() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "box-unbox.ko",
        "value class Item(val text: String)\n\
         fun use(own source: Box<Item>): Unit {\n\
             val extracted = (source).unbox()\n\
             val fromTemporary = Box(Item(\"anonymous\")).unbox()\n\
             println(extracted.text)\n\
             println(fromTemporary.text)\n\
         }",
    );
    let inputs = [SourceUnitInput::new("root", "box-unbox.ko", source, &file)];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let raw = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("Box unbox type product");
    lang_frontend::type_checking::complete_compilation_unit_types(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &raw,
    )
    .expect("Box unbox must reach ownership through final type admission");
    let typed = raw.validate().expect("valid Box unbox types");
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("Box unbox ownership product");
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());

    let unboxes = typed.types().box_unboxes().collect::<Vec<_>>();
    let [(named_call, named_receiver), (temp_call, temp_receiver)] = unboxes.as_slice() else {
        panic!("source-qualified Box unbox facts: {unboxes:?}");
    };
    let unit = source_unit(&names, source);
    let source_box = symbol_named(&owned, &names, unit, "source");
    let named = owned
        .receiver_fact(*named_call)
        .expect("named Box transfer");
    assert_eq!(
        named.source(),
        UnitCallReceiverOrigin::Expression(*named_receiver)
    );
    assert_eq!(named.kind(), UnitReceiverOwnershipKind::Move);
    let UnitReceiverOwnershipTarget::Place(place) = named.target() else {
        panic!("the real named Box source must be consumed");
    };
    assert_eq!(place.root(), source_box);
    let temporary = owned
        .receiver_fact(*temp_call)
        .expect("temporary Box transfer");
    assert_eq!(temporary.kind(), UnitReceiverOwnershipKind::Temporary);
    assert_eq!(
        temporary.target(),
        &UnitReceiverOwnershipTarget::Temporary(*temp_receiver)
    );
    assert!(!owned.drops().iter().any(|drop| {
        drop.target() == UnitDropTarget::Named(source_box)
            || drop.target() == UnitDropTarget::Temporary(*temp_receiver)
    }));
    for binding in ["extracted", "fromTemporary"] {
        let symbol = names.names().source_units()[unit.index()]
            .resolution()
            .symbols()
            .iter()
            .find(|symbol| symbol.name() == binding)
            .expect("owned result binding");
        let payload = UnitSymbolId::new(unit, symbol.id());
        assert!(owned.formed_owned_locals().contains(&payload));
        let named_target = UnitDropTarget::Named(payload);
        assert_eq!(
            owned
                .drops()
                .iter()
                .filter(|drop| drop.target() == named_target)
                .count(),
            1,
            "{binding} owns and destroys the extracted Item"
        );
    }
    assert!(owned.validate().is_ok());
}

#[test]
fn box_unbox_rejects_borrowed_moved_and_actively_loaned_receivers() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "invalid-unbox.ko",
        "value class Item(val text: String)\n\
         fun borrowed(boxed: Box<Item>): Item = boxed.unbox()\n\
         fun repeated(own used: Box<Item>): Unit {\n\
             val value = used.unbox()\n\
             println(value.text)\n\
             println(used.value.text)\n\
         }\n\
         fun withBorrow(boxed: Box<Item>, own item: Item): Unit {}\n\
         fun conflicting(own owner: Box<Item>): Unit {\n\
             withBorrow(owner, owner.unbox())\n\
         }",
    );
    let inputs = [SourceUnitInput::new(
        "root",
        "invalid-unbox.ko",
        source,
        &file,
    )];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("diagnostics instead of internal errors");
    assert_eq!(diagnostic_codes(&owned), ["L0133", "L0131", "L0135"]);
    assert!(
        owned.receiver_facts().is_empty(),
        "invalid ownership must not publish a trusted consumption"
    );
    assert!(owned.validate().is_err());
}

/// SPEC-1380: a field after an index has no named place of its own. Borrow and Copy
/// deliveries lend or copy through the whole element; a Move stays a structured
/// diagnostic, never an `InvalidUnitArgumentPlace` internal error.
#[test]
fn element_field_call_arguments_borrow_the_element_and_reject_moves() {
    let accepted = element_field_arguments("p.look(entries[0].name)\np.keep(entries[0].n)");
    assert_eq!(diagnostic_codes(&accepted), [""; 0]);
    // 字段借用登记整个元素的 place，可复制字段按值传递时复制。
    assert!(
        matches!(accepted.loans(), [loan] if loan.kind() == LoanKind::Shared
        && matches!(loan.target(), UnitLoanTarget::Place(place)
            if place.elements().len() == 1 && place.fields().is_empty()))
    );
    assert!(matches!(accepted.value_deliveries(), [delivery]
        if delivery.kind() == UnitValueDeliveryKind::Copy));

    let moved = element_field_arguments("p.take(entries[0].name)");
    assert_eq!(diagnostic_codes(&moved), ["L0136"]);
}

fn element_field_arguments(body: &str) -> CompilationUnitOwnership {
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        "p/provider.ko",
        "package p\n\
         public class Entry(public val name: String, public val n: Int)\n\
         fun look(name: String): Unit {}\n\
         fun keep(own n: Int): Unit {}\n\
         fun take(own name: String): Unit {}",
    );
    let (consumer_source, consumer) = parsed(
        &mut sources,
        "q/consumer.ko",
        &format!("package q\nimport p.Entry\nfun use(entries: List<Entry>): Unit {{\n{body}\n}}"),
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
        SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
    ];
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = validated_types(&sources, &inputs, &names, &type_environment);
    check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
        .expect("element field arguments must not be internal errors")
}
