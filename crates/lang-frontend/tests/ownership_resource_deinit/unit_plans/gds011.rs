//! G-DS-011: diagnose the actual ownership boundary of loop-return replacement.
//! These are local representatives, not TreeMap's complete generic source or a
//! production admission contract. In particular, a diagnostic pass is not
//! evidence of Refine, native execution or a safe new lowering.
use super::inspect_unit_ownership;
use crate::HEADER;
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{UnitValueDeliveryKind, UnitValueDeliverySource},
    type_checking::UnitExpressionId,
};

fn observe(label: &str, body: &str, call: &str, moved_argument: &str) {
    let text = format!("{HEADER}{body}");
    let mut rooted = false;
    let _ = inspect_unit_ownership(
        &text,
        "gds011-loop-return.ko",
        |sources, parsed, unit, names, owned| {
            let source = parsed.source_id();
            assert_eq!(sources.source_text(source), Ok(text.as_str()));
            let exactly = |fragment: &str| {
                let [(start, _)] = text.match_indices(fragment).collect::<Vec<_>>()[..] else {
                    panic!("one authored fragment {fragment}");
                };
                sources.span(source, start, start + fragment.len()).unwrap()
            };
            let call_span = exactly(call);
            let operand_start = call_span.start() + call.rfind(moved_argument).unwrap();
            let operand_span = sources
                .span(source, operand_start, operand_start + moved_argument.len())
                .unwrap();
            let [reference] = names.references_at(unit, operand_span) else {
                panic!("one actual source-qualified argument reference");
            };
            let UnitReferenceTarget::Symbol(root) = reference.target() else {
                panic!("actual formal or local symbol");
            };
            assert_eq!(reference.source_unit(), unit);
            assert_eq!(root.source_unit(), unit);
            let symbol =
                &names.source_units()[unit.index()].resolution().symbols()[root.symbol().index()];
            assert_eq!(symbol.id(), root.symbol());
            assert!(matches!(
                symbol.kind(),
                SymbolKind::ValueParameter | SymbolKind::Variable
            ));
            assert_eq!(symbol.name(), moved_argument);
            assert_eq!(symbol.span().source_id(), source);
            assert_eq!(sources.slice(symbol.span()), Ok(moved_argument));
            println!(
                "G-DS-011 {label} rooted={rooted} exact operand={operand_span:?} root={root:?} declaration={:?}",
                symbol.span()
            );
            let node_span = |id: UnitExpressionId| {
                assert_eq!(id.source_unit(), unit);
                let span = parsed
                    .ast()
                    .expressions()
                    .get(id.expression())
                    .unwrap()
                    .span();
                assert_eq!(span.source_id(), source);
                span
            };
            let mut deliveries = 0;
            for delivery in owned.value_deliveries() {
                if node_span(delivery.call()) != call_span {
                    continue;
                }
                // The actual checked move must belong to this operand, not
                // another owner, same-spelled symbol, or the returned old value.
                if node_span(delivery.argument()) == operand_span {
                    assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
                    let UnitValueDeliverySource::Place(place) = delivery.source() else {
                        panic!("actual moved formal/local root: {delivery:?}");
                    };
                    assert!(place.is_root());
                    assert_eq!(place.root(), *root);
                    deliveries += 1;
                    println!("G-DS-011 {label} rooted={rooted} exact move={delivery:?}");
                }
            }
            assert!(deliveries <= 1, "duplicate actual checked delivery");
            for diagnostic in owned.diagnostics() {
                let span = diagnostic.primary_span();
                assert_eq!(span.source_id(), source);
                println!(
                    "G-DS-011 {label} rooted={rooted} diagnostic={} span={span:?} source={:?}",
                    diagnostic.code(),
                    sources.slice(span).unwrap()
                );
            }
            for deferred in owned.deferred() {
                let span = node_span(deferred.expression());
                println!(
                    "G-DS-011 {label} rooted={rooted} deferred={:?} span={span:?} source={:?}",
                    deferred.reason(),
                    sources.slice(span).unwrap()
                );
            }
            for drop in owned.drops() {
                let origin = drop.value_origin();
                assert_eq!(origin.source_id(), source);
                println!(
                    "G-DS-011 {label} rooted={rooted} actual drop={drop:?} source={:?}",
                    sources.slice(origin).unwrap()
                );
            }
            println!(
                "G-DS-011 {label} rooted={rooted} actual conditional owners={:?}; primitives={:?}; field replacements={:?}; loans={:?}; borrow bindings={:?}; binding Ends={:?}",
                owned.conditional_owners(),
                owned.ownership_primitives(),
                owned.field_replacements(),
                owned.loans(),
                owned.borrow_results().bindings(),
                owned.borrow_results().ends()
            );
            let valid = owned.diagnostics().is_empty() && owned.deferred().is_empty();
            if valid {
                assert_eq!(
                    deliveries, 1,
                    "validated product must contain exact source move"
                );
                assert!(owned.clone().validate().is_ok());
            } else {
                assert!(owned.clone().validate().is_err());
            }
            println!(
                "G-DS-011 {label} rooted={rooted} FE validated={valid}; diagnostics={} deferred={} exact-moves={deliveries}; SSA/LLVM/native=not-run",
                owned.diagnostics().len(),
                owned.deferred().len()
            );
            rooted = true;
        },
    );
}

#[test]
#[ignore = "G-DS-011 actual FE diagnostic, no ordinary lowering claim"]
fn direct_holder_loop_return_replace() {
    // Concrete version of TreeMap.put's return replace(&this.vals[x], value).
    // Both successful paths consume the incoming owner exactly once.
    observe(
        "direct-holder-replace",
        r#"class Holder(var vals: MutableList<Guard>) {
    inout fun put(own incoming: Guard, hit: Boolean): Guard? {
        while (hit) {
            return replace(&this.vals[0], incoming)
        }
        this.vals.add(incoming)
        return null
    }
}"#,
        "replace(&this.vals[0], incoming)",
        "incoming",
    );
}

#[test]
#[ignore = "G-DS-011 nested operand loop diagnostic, not a return-edge exemption"]
fn nested_return_operand_while_break() {
    // The return operand starts outside the loop; consuming the owner and
    // breaking from its inner loop still reaches the operand's continuation.
    // Only the preexisting adjacent no-return fixture is a strict known
    // deferral; this representative records its actual checked product.
    observe(
        "nested-return-while-break",
        r#"fun consume(own item: Guard): Unit {}
fun run(flag: Boolean): Int {
    val guard = Guard()
    return if (flag) {
        while (flag) { consume(guard); break }
        tick()
        1
    } else { 2 }
}"#,
        "consume(guard)",
        "guard",
    );
}

#[test]
#[ignore = "G-DS-011 return operand continue diagnostic, not a return-edge exemption"]
fn return_operand_continue_after_reinitialization() {
    // The move happens during a return operand but this branch explicitly
    // continues the outer loop. Reinitialization preserves a lawful next
    // generation; it does not make the moved old owner a returned value.
    observe(
        "return-operand-continue",
        r#"fun consume(own item: Guard): Unit {}
fun run(flag: Boolean): Int {
    var guard = Guard()
    var index = 0
    while (index < 2) {
        return if (flag && index == 0) {
            consume(guard)
            guard = Guard()
            index = index + 1
            continue
        } else { 1 }
    }
    return 0
}"#,
        "consume(guard)",
        "guard",
    );
}

#[test]
#[ignore = "G-DS-011 generic nullable List representative, actual FE diagnostic only"]
fn generic_holder_nullable_list_loop_return_replace() {
    // Preserve the DS source's generic nullable storage, dynamic selected
    // index and named Value delivery. This is a reduced authored
    // representative rather than the original complete TreeMap body.
    observe(
        "generic-holder-nullable-list-replace",
        r#"class Holder<V>(var vals: MutableList<V?>) {
    inout fun put(own value: V, hit: Boolean, x: Int): V? {
        while (hit) {
            return replace(&this.vals[x], value)
        }
        this.vals.add(value)
        return null
    }
}
fun exercise(): Unit {
    var holder = Holder<Guard>(mutableListOf<Guard?>(Guard()))
    val old = holder.put(Guard(), true, 0)
    tick()
}"#,
        "replace(&this.vals[x], value)",
        "value",
    );
}
