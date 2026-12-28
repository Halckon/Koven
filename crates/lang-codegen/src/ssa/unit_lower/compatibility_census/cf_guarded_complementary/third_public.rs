//! Actual four-root/three-sibling Unit route, reusing original public fixture.
use super::*;
use crate::ssa::model::Origin;

#[test]
fn third_guarded_complementary_requires_actual_refine_ssa_llvm_and_order() {
    let fixture = include_str!(
        "../../../../../../lang-cli/tests/project_cli/complementary_resource_project.rs"
    );
    let literal = |name: &str| {
        fixture
            .split_once(&format!("const {name}: &str = \""))
            .unwrap()
            .1
            .split_once("\";")
            .unwrap()
            .0
            .replace("\\n", "\n")
            .replace("\\\"", "\"")
    };
    // Same exact authored source mutations as the public native fixture.
    let anchor = "    val second = Guard(\"second\")\n";
    let base = original();
    assert_eq!(base.matches(anchor).count(), 1);
    let outer = format!("{OUTER}{}", literal("THIRD_FALSE"));
    let caller = base
        .replacen(anchor, &format!("{anchor}{}", literal("THIRD_ROOT")), 1)
        .replacen(OUTER, &outer, 1);
    let third = literal("THIRD_SINK");
    for reverse in [false, true] {
        let mut files = [
            ("Main.ko", caller.as_str()),
            ("SinkFirst.ko", FIRST),
            ("SinkSecond.ko", SECOND),
            ("SinkThird.ko", third.as_str()),
        ];
        if reverse {
            files.reverse();
        }
        let mut sources = SourceMap::new();
        let descriptors = files
            .iter()
            .map(|(path, body)| {
                let id = sources.add_source(format!("src/{path}"), *body).unwrap();
                UnitSourceDescriptor::new("src", *path, id)
            })
            .collect();
        let (environment, types) = standard_environments();
        let snapshot = analyze_unit_names(sources, descriptors, environment).unwrap();
        let sources = snapshot.sources();
        let inputs = snapshot.inputs();
        let names = snapshot.validated_names().unwrap();
        let index = names.names().index();
        let raw = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
        complete_compilation_unit_types(sources, &inputs, names, &types, &raw).unwrap();
        let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &types, raw)
            .unwrap()
            .into_result()
            .unwrap();
        assert!(owned.diagnostics().is_empty());
        let declaration = |name: &str| {
            index
                .declarations()
                .iter()
                .find(|row| row.kind() == SymbolKind::Function && row.name() == name)
                .unwrap()
        };
        let work = declaration("work");
        let main = declaration("main");
        let sinks = ["sinkFirst", "sinkSecond", "sinkThird"].map(declaration);
        let file = |id| {
            inputs
                .iter()
                .find(|row| row.source_id() == id)
                .unwrap()
                .parsed()
        };
        let work_file = file(work.name_span().source_id());
        let worker = work_file.ast().items().get(work.root()).unwrap().span();
        let at = |text: &str| {
            let [span] = work_file
                .ast()
                .expressions()
                .iter()
                .filter_map(|(_, node)| {
                    let span = node.span();
                    (span.start() >= worker.start()
                        && span.end() <= worker.end()
                        && sources.slice(span) == Ok(text))
                    .then_some(span)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual authored expression {text}");
            };
            span
        };
        let view = prepared_resource_refine_view(sources, &inputs, names, &types, &typed, &owned)
            .unwrap()
            .expect("authentic guarded third receipt");
        let (item, proof) = view.callers().first_key_value().unwrap();
        assert_eq!(*item, UnitItemId::new(work.source_unit(), work.root()));
        assert_eq!(view.callers().len(), 1);
        let guarded = proof.guarded_complementary().unwrap();
        let third = guarded.third_sibling().unwrap();
        assert_eq!(
            third.delivery().3,
            UnitCallableTarget::Declaration(sinks[2].id())
        );
        let (lowered, completed) = observe(|| {
            crate::ssa::unit_lower::lower_prepared_resource_unit(&view, main.id(), false, None)
        });
        let (program, entry, formatter) = lowered.expect("actual guarded third SSA");
        assert!(formatter.is_none());
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert_eq!(
            program
                .module(entry.module())
                .unwrap()
                .function(entry)
                .unwrap()
                .origin,
            Origin::Source(work_file.ast().items().get(main.root()).unwrap().span())
        );
        let sink_spans = sinks.map(|row| {
            file(row.name_span().source_id())
                .ast()
                .items()
                .get(row.root())
                .unwrap()
                .span()
        });
        let sink_expression = |i: usize, text: &str| {
            let [span] = file(sinks[i].name_span().source_id())
                .ast()
                .expressions()
                .iter()
                .filter_map(|(_, node)| {
                    (sources.slice(node.span()) == Ok(text)).then_some(node.span())
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual sink {text}");
            };
            span
        };
        physical::third::verify(
            &program,
            &completed,
            physical::Source {
                worker,
                sinks: [sink_spans[0], sink_spans[1]],
                sink_outputs: [
                    sink_expression(0, "println(\"take first\")"),
                    sink_expression(1, "println(\"take second\")"),
                ],
                sink_literals: [
                    sink_expression(0, "\"take first\""),
                    sink_expression(1, "\"take second\""),
                ],
                controls: [at(&outer), at(INNER)],
                conditions: ["enabled", "takeFirst"].map(at),
                formations: [
                    "Guard(\"first\")",
                    "Guard(\"sentinel\")",
                    "Guard(\"second\")",
                ]
                .map(at),
                labels: ["\"first\"", "\"sentinel\"", "\"second\""].map(at),
                calls: ["sinkFirst(first)", "sinkSecond(second)"].map(at),
                output: at("println(\"join\")"),
                join_literal: at("\"join\""),
                returned: at("return"),
                sentinel: proof.ordinary().unwrap().value_origin(),
                false_local: None,
            },
            physical::third::Third {
                sink: sink_spans[2],
                sink_output: sink_expression(2, "println(\"take third\")"),
                sink_literal: sink_expression(2, "\"take third\""),
                formation: at("Guard(\"third\")"),
                label: at("\"third\""),
                call: at("sinkThird(third)"),
            },
        );
        assert!(owned.validate().is_err());
    }
}
