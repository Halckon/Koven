//! Real ordinary Unit completion for the three original native Range selectors.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::model::{EntityId, Operation, Origin, Ownership, SsaTypeKind, TerminatorKind};

fn native_source(test: &str) -> &'static str {
    let native = include_str!("../../../../../lang-cli/tests/native_cli/integer_range.rs");
    let signature = format!("fn {test}() {{");
    let (_, test) = native
        .split_once(signature.as_str())
        .expect("exact native test");
    let (_, text) = test
        .split_once(concat!("r#", "\""))
        .expect("original fixture");
    text.split_once(concat!("\"", "#,"))
        .expect("fixture raw string boundary")
        .0
}

#[test]
fn first_class_range_when_uses_refine_with_registered_membership() {
    for (test, factory) in [
        ("when_accepts_a_named_range_value", false),
        ("when_accepts_a_range_parameter", false),
        (
            "when_evaluates_a_range_factory_once_per_reached_selector",
            true,
        ),
    ] {
        let text = native_source(test);
        for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
            let unit = analyze("range.ko", text).expect("exact native text is legal in this Unit");
            let declaration = |name| unit.declaration(name, SymbolKind::Function);
            let main = declaration("main");
            let (lowered, routes) = observe(|| unit.lower_entry(main));
            let (program, entry) = lowered.expect("real ordinary Unit emits");
            crate::ssa::verify::verify_program(&program)
                .expect("the actual emitted program verifies");

            let module = program.module(entry.module()).unwrap();
            let main_body = module.function(entry).unwrap();
            assert_eq!(
                main_body.origin,
                Origin::Source(unit.declaration_span(main))
            );
            let emitted = |name| {
                let origin = Origin::Source(unit.declaration_span(declaration(name)));
                let [function] = module
                    .functions
                    .iter()
                    .filter(|function| function.origin == origin)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("{test}: exactly one emitted instance for {name}");
                };
                function
            };
            let probe = emitted("probe");
            assert_eq!(main_body.instructions.iter().filter(|call| {
                matches!(call.operation, Operation::DirectCall { callee, .. } if callee == probe.id())
            }).count(), 2, "{test}: actual main calls the same source-authenticated probe twice");
            let span = probe.origin.span();
            let key = (probe.name.clone(), span.start(), span.end());
            let completed = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            assert_eq!(completed, ["refine"], "{test}: genuine probe route");

            let [(membership, value, range)] = probe
                .instructions
                .iter()
                .filter_map(|instruction| {
                    let Operation::IntegerRangeContains { value, range } = instruction.operation
                    else {
                        return None;
                    };
                    Some((instruction, value, range))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("{test}: exactly one actual canonical membership in the selected body");
            };
            let range_type = probe
                .entity(EntityId::Value(range))
                .unwrap()
                .ty
                .semantic_type();
            let endpoint = probe
                .entity(EntityId::Value(value))
                .unwrap()
                .ty
                .semantic_type();
            assert_eq!(module.integer_range_endpoint(range_type), Some(endpoint));
            assert!(module.valid_integer_range_type(range_type, endpoint));
            assert_eq!(module.type_ownership(range_type), Some(Ownership::Copyable));
            assert!(matches!(
                module.type_kind(endpoint),
                Some(SsaTypeKind::Integer {
                    bits: 32,
                    signed: true
                })
            ));
            let [EntityId::Value(condition)] = membership.results.as_slice() else {
                panic!("{test}: one Boolean result");
            };
            let branch = probe
                .block(membership.block)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap();
            assert!(
                matches!(branch.kind, TerminatorKind::Conditional { condition: selected, .. } if selected == *condition)
            );

            if factory {
                let bounds = emitted("bounds");
                let [producer] = probe.instructions.iter().filter(|instruction| {
                    matches!(instruction.operation, Operation::DirectCall { callee, .. } if callee == bounds.id())
                }).collect::<Vec<_>>()[..]
                else {
                    panic!("{test}: the exact factory is dispatched once");
                };
                assert_eq!(producer.results, [EntityId::Value(range)]);
            }
        }
    }
}
