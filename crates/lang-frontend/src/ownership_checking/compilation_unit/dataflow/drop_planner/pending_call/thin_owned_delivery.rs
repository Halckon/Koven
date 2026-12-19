//! Exact ordinary caller transfer; not a callee cleanup proof or a callable ABI.
mod ingress;
use super::*;
use crate::{
    name_resolution::DeclarationId,
    ownership_checking::{UnitCallableOrigin, UnitValueDeliveryKind},
    parser::Expression,
    type_checking::{
        BuiltinType, CompilationUnitTypes, ExpressionCategory, ParameterMode, UnitCallTarget,
        UnitCallableTarget, UnitTypeKind,
    },
};
pub(in crate::ownership_checking::compilation_unit) use ingress::retain_direct_only_relays;

/// Delivery to the sole owning formal, observed at actual normal-return pending removal.
/// An owned relay receipt also binds the unique original incoming thin delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitThinOwnedDelivery {
    call: UnitExpressionId,
    argument: UnitExpressionId,
    declaration: DeclarationId,
    formal: UnitSymbolId,
    origin: Span,
    relay: Option<Relay>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Relay {
    declaration: DeclarationId,
    formal: UnitSymbolId,
    incoming: Option<(UnitExpressionId, UnitExpressionId)>,
}

impl UnitThinOwnedDelivery {
    /// Source-qualified outer call site.
    #[must_use]
    pub const fn call(self) -> UnitExpressionId {
        self.call
    }

    /// The first positional argument is itself the lambda formation.
    #[must_use]
    pub const fn argument(self) -> UnitExpressionId {
        self.argument
    }

    /// Exact direct declaration and its sole formal, at positional slot zero.
    #[must_use]
    pub const fn destination(self) -> (DeclarationId, UnitSymbolId) {
        (self.declaration, self.formal)
    }

    /// Actual owner-formation span from the removed temporary.
    #[must_use]
    pub const fn origin(self) -> Span {
        self.origin
    }

    /// Report the original call, original formation, and source callable/formal
    /// of a one-hop retirement. The incoming receipt is still independently required.
    #[must_use]
    pub fn relay_source(
        self,
    ) -> Option<(
        UnitExpressionId,
        UnitExpressionId,
        DeclarationId,
        UnitSymbolId,
    )> {
        let relay = self.relay?;
        let (call, formation) = relay.incoming?;
        Some((call, formation, relay.declaration, relay.formal))
    }

    pub(in crate::ownership_checking) fn is_direct(self) -> bool {
        self.relay.is_none()
    }

    pub(super) fn removed(
        checker: &super::super::Checker<'_>,
        pending: &PendingTemporary,
        point: PlannerDropPoint,
    ) -> Option<Self> {
        let PlannerDropPoint::CallReturn(returning) = point else {
            return None;
        };
        let PendingOwner::Temporary(argument) = pending.target else {
            return None;
        };
        if !pending.transfers_at_call
            || pending.control != returning
            || pending.rc_projection.is_some()
            || pending.owned_callable_carrier.is_some()
            || pending.replace_call_consumer.is_some()
        {
            return None;
        }
        let ast = checker.parsed.ast();
        let node = ast.expressions().get(argument).ok()?;
        if node.span() != pending.origin {
            return None;
        }
        let call = checker.unit_expression(returning);
        let argument = checker.unit_expression(argument);
        let (category, relay) = match pending.closure {
            Some(formation)
                if argument.expression() == formation
                    && checker.captures_of(formation).next().is_none()
                    && matches!(node.payload(), Expression::Lambda { move_span: Some(_), parameters, .. }
                    if parameters.is_empty()) =>
            {
                (ExpressionCategory::Temporary, None)
            }
            None if matches!(node.payload(), Expression::Name)
                && pending.loop_depth == 0
                && pending.iteration_scopes.is_empty() =>
            {
                (
                    ExpressionCategory::Place,
                    Some(Self::relay_endpoint(checker, pending, call, argument)?),
                )
            }
            _ => return None,
        };
        let typed = checker.typed.call(call)?;
        let UnitCallTarget::Declaration(declaration) = typed.target() else {
            return None;
        };
        let [mapped] = typed.arguments() else {
            return None;
        };
        let Expression::Call {
            callee, arguments, ..
        } = ast.expressions().get(returning).ok()?.payload()
        else {
            return None;
        };
        let [source] = arguments.as_slice() else {
            return None;
        };
        let [contract] = checker.contracts_by_call.get(&call)?.as_slice() else {
            return None;
        };
        let signature = checker
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let [formal] = signature.parameters() else {
            return None;
        };
        let int = checker.typed.types().builtin(BuiltinType::Int)?;
        if source.value != argument.expression()
            || source.mode_marker.is_some()
            || source.named_prefix.is_some()
            || (
                mapped.argument_index(),
                mapped.parameter_index(),
                mapped.mode(),
            ) != (0, 0, ParameterMode::Value)
            || contract.call() != call
            || contract.argument() != argument
            || contract.kind() != UnitCallArgumentOwnershipKind::Value
            || contract.crosses_thread()
            || contract.category() != category
            || relay.is_some_and(|source| {
                source.declaration == declaration
                    || pending.owner.is_some()
                    || !ast
                        .expressions()
                        .get(*callee)
                        .is_ok_and(|node| matches!(node.payload(), Expression::Name))
            })
            || contract.parameter_index() != 0
            || contract.parameter_type() != formal.ty()
            || contract.argument_span() != pending.origin
            || contract.parameter_span() != Some(formal.span())
            || typed.receiver().is_some()
            || typed.borrow_return().is_some()
            || typed.aborts()
            || !typed.instance().type_arguments().is_empty()
            || typed.return_type() != int
            || signature.target() != UnitCallableTarget::Declaration(declaration)
            || signature.receiver().is_some()
            || !signature.type_parameters().is_empty()
            || !signature.has_body()
            || signature.return_type() != int
            || formal.mode() != ParameterMode::Value
            || formal.ty() != mapped.parameter_type()
            || checker.typed.expression_type(argument) != Some(formal.ty())
            || !matches!(checker.typed.types().get(formal.ty()),
                Some(UnitTypeKind::Function { move_only: true, parameters, return_type })
                    if parameters.is_empty() && *return_type == int)
        {
            return None;
        }
        Some(Self {
            call,
            argument,
            declaration,
            formal: formal.symbol()?,
            origin: pending.origin,
            relay,
        })
    }

    // Only the immediate expression body of a plain callable with one owned
    // formal can relay. The pending owner itself was removed by the caller.
    fn relay_endpoint(
        checker: &super::super::Checker<'_>,
        pending: &PendingTemporary,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> Option<Relay> {
        let ty = checker.typed.expression_type(argument)?;
        let int = checker.typed.types().builtin(BuiltinType::Int)?;
        if !matches!(checker.typed.types().get(ty),
            Some(UnitTypeKind::Function {move_only: true, parameters, return_type})
                if parameters.is_empty() && *return_type == int)
        {
            return None;
        }
        let declaration = checker.thin_relay_expression_owner(call)?;
        let signature = checker
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let [formal] = signature.parameters() else {
            return None;
        };
        let symbol = formal.symbol()?;
        let delivery = checker.thin_relay_delivery(call, argument)?;
        if signature.target() != UnitCallableTarget::Declaration(declaration)
            || !signature.type_parameters().is_empty()
            || signature.receiver().is_some()
            || signature.borrow_return().is_some()
            || signature.return_type() != int
            || formal.mode() != ParameterMode::Value
            || checker.typed.expression_type(argument) != Some(formal.ty())
            || symbol.source_unit() != checker.source_unit
            || pending.prior_symbols.contains(&symbol)
            || delivery.kind() != UnitValueDeliveryKind::Move
            || delivery.span() != pending.origin
            || !delivery
                .place()
                .is_some_and(|place| place.is_root() && place.root() == symbol)
        {
            return None;
        }
        Some(Relay {
            declaration,
            formal: symbol,
            incoming: None,
        })
    }
}

/// Publish only undisputed receipts from the same successful ordinary Unit.
pub(in crate::ownership_checking::compilation_unit) fn publish_thin_owned_deliveries(
    receipts: Vec<UnitThinOwnedDelivery>,
    provenance: &crate::ownership_checking::callable_provenance::UnitCallableFacts,
    typed: &CompilationUnitTypes,
) -> std::collections::BTreeMap<UnitExpressionId, UnitThinOwnedDelivery> {
    let mut indexed = std::collections::BTreeMap::new();
    for receipt in receipts {
        let call = receipt.call();
        if !provenance.entered_calls.contains(&call)
            || provenance.call_dispatch.get(&call) != Some(&true)
            || !provenance.completed_arguments.contains(&receipt.argument())
        {
            continue;
        }
        // A duplicate completed traversal cannot certify a unique transfer.
        indexed
            .entry(call)
            .and_modify(|prior| *prior = None)
            .or_insert(Some(receipt));
    }
    let mut published = indexed
        .iter()
        .filter_map(|(&call, receipt)| {
            let receipt = receipt.as_ref()?;
            receipt.is_direct().then_some((call, *receipt))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut relay_inputs = None;
    for (&call, &pending) in &indexed {
        let Some(mut receipt) = pending else {
            continue;
        };
        let Some(mut relay) = receipt.relay else {
            continue;
        };
        if relay.incoming.is_some()
            || receipt.declaration == relay.declaration
            || typed.call(call).is_none_or(|row| row.target() != UnitCallTarget::Declaration(receipt.declaration))
            || !typed.signatures().declaration(receipt.declaration)
                .and_then(|row| row.callable())
                .is_some_and(|signature| {
                    matches!(signature.parameters(), [formal] if formal.symbol() == Some(receipt.formal)
                        && formal.mode() == ParameterMode::Value)
                })
        {
            continue;
        }
        let (origins, incoming) = relay_inputs.get_or_insert_with(|| {
            let arguments = indexed
                .values()
                .flatten()
                .filter(|row| row.relay.is_some())
                .map(|row| row.argument())
                .collect::<std::collections::BTreeSet<_>>();
            let targets = indexed
                .values()
                .flatten()
                .filter_map(|row| row.relay.map(|relay| relay.declaration))
                .collect::<std::collections::BTreeSet<_>>();
            let mut origins = std::collections::BTreeMap::new();
            let mut incoming = std::collections::BTreeMap::new();
            for fact in &provenance.origins {
                let expression = fact.expression();
                if arguments.contains(&expression) {
                    origins
                        .entry(expression)
                        .and_modify(|prior| *prior = None)
                        .or_insert(Some(fact));
                }
            }
            for row in typed.calls() {
                let UnitCallTarget::Declaration(target) = row.target() else {
                    continue;
                };
                if targets.contains(&target)
                    && provenance.entered_calls.contains(&row.expression())
                    && provenance.call_dispatch.get(&row.expression()) == Some(&true)
                {
                    // Count even a dispatched call without its own receipt.
                    incoming
                        .entry(target)
                        .and_modify(|prior| *prior = None)
                        .or_insert(Some(row.expression()));
                }
            }
            (origins, incoming)
        });
        if !origins
            .get(&receipt.argument())
            .copied()
            .flatten()
            .is_some_and(|fact| {
                fact.origin() == UnitCallableOrigin::Parameter(relay.formal)
                    && fact.span() == receipt.origin()
            })
        {
            continue;
        }
        let Some(predecessor) = incoming.get(&relay.declaration).copied().flatten() else {
            continue;
        };
        if predecessor == call {
            continue;
        }
        let Some(incoming_receipt) = published.get(&predecessor).filter(|previous| {
            previous.is_direct() && previous.destination() == (relay.declaration, relay.formal)
        }) else {
            continue;
        };
        relay.incoming = Some((incoming_receipt.call(), incoming_receipt.argument()));
        receipt.relay = Some(relay);
        published.insert(call, receipt);
    }
    published
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::{UnitLoweringFacts, compilation_unit::formed_tests::Fixture};

    const ORIGINAL: &str = include_str!(
        "../../../../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/cb03_owned_no_capture.ko"
    );

    #[test]
    fn validated_thin_owned_delivery_keeps_the_exact_normal_return_identity() {
        let fixture = Fixture::new(&[("cb03.ko", ORIGINAL)]);
        let owned = fixture.shared().validate().expect("valid frontend facts");
        let owner = owned.ownership();
        let at = |needle| checker_id(&fixture, needle);
        let call = at("callOnce(move { 21 })");
        let formation = at("move { 21 }");
        let fact = owner
            .thin_owned_delivery_at(call)
            .expect("exact caller transfer");
        let UnitCallTarget::Declaration(callee) =
            fixture.typed.types().call(call).unwrap().target()
        else {
            panic!("the original selects an ordinary declaration");
        };
        assert_eq!(fact.call(), call);
        assert_eq!(fact.argument(), formation);
        assert_eq!(fact.destination(), (callee, fixture.symbol(0, "body")));
        assert_eq!(fixture.sources.slice(fact.origin()), Ok("move { 21 }"));
        assert!(owner.thin_owned_delivery_at(formation).is_none());
        assert!(
            publish_thin_owned_deliveries(
                vec![*fact, *fact],
                &owner.callable_provenance,
                fixture.typed.types()
            )
            .is_empty(),
            "duplicate completion does not authenticate a unique transfer"
        );
        let mut provenance = owner.callable_provenance.clone();
        provenance.call_dispatch.insert(call, false);
        assert!(
            publish_thin_owned_deliveries(vec![*fact], &provenance, fixture.typed.types())
                .is_empty(),
            "a prefabricated receipt cannot give dispatch authority"
        );
    }

    #[test]
    fn thin_owned_delivery_stays_absent_for_capturing_and_forwarded_operands() {
        for (text, needle) in [
            (
                "fun take(own body: move () -> Int): Int = body()\nfun caller(x: Int): Int = take(move { x })\n",
                "take(move { x })",
            ),
            (
                "fun take(own body: move () -> Int): Int = body()\nfun main(): Unit { val f = move { 21 }; val out = take(f); println(\"${out}\") }",
                "take(f)",
            ),
        ] {
            let fixture = Fixture::new(&[("cb03-controls.ko", text)]);
            let owned = fixture
                .shared()
                .validate()
                .expect("valid frontend, unsupported receipt");
            let ownership = owned.ownership();
            let call = checker_id(&fixture, needle);
            assert_eq!(ownership.call_may_dispatch(call), Some(true));
            assert!(ownership.thin_owned_delivery_at(call).is_none());
        }
        let fixture = Fixture::new(&[("cb03-no-caller.ko", ORIGINAL.lines().next().unwrap())]);
        let owned = fixture
            .shared()
            .validate()
            .expect("valid declaration alone");
        assert!(owned.ownership().thin_owned_deliveries.is_empty());
    }

    #[test]
    fn owned_formal_forward_receipt_binds_the_actual_incoming_and_terminal_call() {
        use crate::ownership_checking::{
            UnitCallableOrigin, UnitDropPoint, UnitDropTarget, UnitValueDeliveryKind,
        };

        const FORWARDED: &str = include_str!(
            "../../../../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/cb03_owned_forwarded.ko"
        );
        let fixture = Fixture::new(&[("cb03-owned-forwarded.ko", FORWARDED)]);
        let checked = fixture.shared().validate().expect("valid forwarded move");
        let ownership = checked.ownership();
        let at = |text| checker_id(&fixture, text);
        let incoming = at("relay(move { 21 })");
        let forward = at("callOnce(relayBody)");
        let operand = at("relayBody");
        let invocation = at("callback()");
        let relay_formal = fixture.symbol(0, "relayBody");
        let terminal_formal = fixture.symbol(0, "callback");

        assert_eq!(ownership.call_may_dispatch(forward), Some(true));
        assert!(ownership.call_argument_completed(operand));
        assert!(matches!(
            ownership.callable_origin(operand).map(|fact| fact.origin()),
            Some(UnitCallableOrigin::Parameter(formal)) if formal == relay_formal
        ));
        let moves = ownership
            .value_deliveries()
            .iter()
            .filter(|fact| fact.call() == forward && fact.argument() == operand)
            .collect::<Vec<_>>();
        let [value_move] = moves.as_slice() else {
            panic!("expected the semantic delivery of one source-qualified Value operand");
        };
        assert_eq!(value_move.kind(), UnitValueDeliveryKind::Move);
        assert!(
            value_move
                .place()
                .is_some_and(|place| place.is_root() && place.root() == relay_formal)
        );

        let terminal_drops = ownership
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Named(terminal_formal))
            .collect::<Vec<_>>();
        let [terminal_drop] = terminal_drops.as_slice() else {
            panic!("expected exactly one terminal formal drop");
        };
        assert_eq!(terminal_drop.point(), UnitDropPoint::CallReturn(invocation));
        assert!(!terminal_drop.is_conditional_temporary());
        assert!(
            ownership
                .drops()
                .iter()
                .all(|drop| drop.target() != UnitDropTarget::Named(relay_formal))
        );

        let input = *ownership
            .thin_owned_delivery_at(incoming)
            .expect("original formation");
        // The direct-only native lookup cannot accidentally admit a relay.
        assert!(ownership.thin_owned_delivery_at(forward).is_none());
        let hop = *ownership
            .thin_owned_forward_at(forward)
            .expect("same-pass relay receipt");
        assert_eq!(hop.call(), forward);
        assert_eq!(hop.argument(), operand);
        assert_eq!(fixture.sources.slice(hop.origin()), Ok("relayBody"));
        assert_eq!(
            hop.relay_source(),
            Some((
                incoming,
                input.argument(),
                input.destination().0,
                relay_formal
            ))
        );
        let UnitCallTarget::Declaration(target) =
            fixture.typed.types().call(forward).unwrap().target()
        else {
            panic!("the relay has a direct owned target");
        };
        assert_eq!(hop.destination(), (target, terminal_formal));

        // Revalidate the producer's undelivered records, not the completed relay.
        let mut unpublished = hop;
        unpublished.relay.as_mut().unwrap().incoming = None;
        let provenance = &ownership.callable_provenance;
        let typed = fixture.typed.types();
        assert!(
            !publish_thin_owned_deliveries(
                vec![input, unpublished, unpublished],
                provenance,
                typed
            )
            .contains_key(&forward)
        );
        assert!(
            !publish_thin_owned_deliveries(vec![unpublished], provenance, typed)
                .contains_key(&forward)
        );
        let mut not_dispatched = provenance.clone();
        not_dispatched.call_dispatch.insert(forward, false);
        assert!(
            !publish_thin_owned_deliveries(vec![input, unpublished], &not_dispatched, typed)
                .contains_key(&forward)
        );
        let mut ambiguous_origin = provenance.clone();
        let repeated_origin = ambiguous_origin
            .origins
            .iter()
            .find(|fact| fact.expression() == operand)
            .copied()
            .expect("published source origin");
        ambiguous_origin.origins.push(repeated_origin);
        assert!(
            !publish_thin_owned_deliveries(vec![input, unpublished], &ambiguous_origin, typed)
                .contains_key(&forward)
        );
        let mut wrong_formal = unpublished;
        wrong_formal.relay.as_mut().unwrap().formal = terminal_formal;
        assert!(
            !publish_thin_owned_deliveries(vec![input, wrong_formal], provenance, typed)
                .contains_key(&forward)
        );
        let mut wrong_target = unpublished;
        wrong_target.formal = relay_formal;
        assert!(
            !publish_thin_owned_deliveries(vec![input, wrong_target], provenance, typed)
                .contains_key(&forward)
        );

        let repeated = FORWARDED.replace(
            "val result = relay(move { 21 })",
            r#"val result = relay(move { 21 })
    val second = relay(move { 22 })
    println("${second}")"#,
        );
        let repeated = Fixture::new(&[("cb03-ambiguous-entrance.ko", &repeated)]);
        let repeated_owned = repeated
            .shared()
            .validate()
            .expect("two valid frontend dispatches");
        assert!(
            repeated_owned
                .ownership()
                .thin_owned_forward_at(checker_id(&repeated, "callOnce(relayBody)"))
                .is_none()
        );
    }

    #[test]
    fn owned_relay_receipt_refuses_its_indirect_ingress_but_not_an_unrelated_callable() {
        const FORWARDED: &str = include_str!(
            "../../../../../../../lang-codegen/src/ssa/unit_plan_tests/fixtures/cb03_owned_forwarded.ko"
        );
        for (addressed, retains_hop) in [("relay", false), ("other", true)] {
            let program = format!(
                "fun other(own otherBody: move () -> Int): Int = otherBody()\n{}",
                FORWARDED.replace(
                    "val result = relay(move { 21 })",
                    &format!("val result = relay(move {{ 21 }})\n    val indirect = ::{addressed}\n    val extra = indirect(move {{ 22 }})\n    println(\"${{extra}}\")"),
                ),
            );
            let fixture = Fixture::new(&[("cb03-indirect-entrance.ko", &program)]);
            let checked = fixture
                .shared()
                .validate()
                .expect("valid direct and indirect source");
            let ownership = checked.ownership();
            let source_call = checker_id(&fixture, "relay(move { 21 })");
            let indirect = checker_id(&fixture, "indirect(move { 22 })");
            let forward = checker_id(&fixture, "callOnce(relayBody)");
            assert!(ownership.thin_owned_delivery_at(source_call).is_some());
            assert_eq!(
                fixture.typed.types().call(indirect).unwrap().target(),
                UnitCallTarget::FunctionValue
            );
            assert_eq!(ownership.call_may_dispatch(indirect), Some(true));
            assert_eq!(
                ownership.thin_owned_forward_at(forward).is_some(),
                retains_hop
            );
        }
    }

    #[test]
    fn independent_relays_remain_exact_across_sources() {
        let programs = (0..3)
            .map(|source| {
                let mut text = String::new();
                for chain in source * 8..(source + 1) * 8 {
                    use std::fmt::Write;
                    writeln!(text, "fun terminal{chain}(own cb: move () -> Int): Int = cb()").unwrap();
                    writeln!(text, "fun relay{chain}(own body: move () -> Int): Int = terminal{chain}(body)").unwrap();
                    writeln!(text, "fun driver{chain}(): Int {{ val result = relay{chain}(move {{ 21 }})\nreturn result }}").unwrap();
                }
                text
            })
            .collect::<Vec<_>>();
        let fixture = Fixture::new(&[
            ("a.ko", &programs[0]),
            ("b.ko", &programs[1]),
            ("c.ko", &programs[2]),
        ]);
        let checked = fixture.shared().validate().expect("independent chains");
        let ownership = checked.ownership();
        for source in 0..3 {
            let at = |text: &str| {
                UnitExpressionId::new(fixture.source(source), fixture.expression(source, text))
            };
            for chain in source * 8..(source + 1) * 8 {
                let input = at(&format!("relay{chain}(move {{ 21 }})"));
                let output = at(&format!("terminal{chain}(body)"));
                let incoming = ownership
                    .thin_owned_delivery_at(input)
                    .expect("direct transfer");
                let (predecessor, formation, declaration, formal) = ownership
                    .thin_owned_forward_at(output)
                    .expect("source-qualified relay")
                    .relay_source()
                    .expect("published predecessor");
                assert_eq!((predecessor, formation), (input, incoming.argument()));
                assert_eq!((declaration, formal), incoming.destination());
            }
        }
    }

    fn checker_id(fixture: &Fixture, needle: &str) -> UnitExpressionId {
        UnitExpressionId::new(fixture.source(0), fixture.expression(0, needle))
    }
}
