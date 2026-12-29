//! Adjacent legal or deliberately unsupported shapes must not acquire the
//! exact MutableList val/constant/last-use member lane. Inspect actual trace,
//! not an assumed Compatibility route for other valid families.
use super::*;

#[test]
fn v1_1498_indexed_shared_member_adjacent_refusals() {
    let raw = CASES[0].raw;
    let dynamic = raw.replace(
        "    val n = peers[0].number()",
        "    val i = 0\n    val n = peers[i].number()",
    );
    let mutable = raw.replace("val peers =", "var peers =");
    let factory = raw
        .replace(
            "fun main()",
            "fun factory(): MutableList<Peer> = mutableListOf(Peer(7))\nfun main()",
        )
        .replace(
            "val peers = mutableListOf(Peer(7))",
            "val peers = factory()",
        );
    let inout = raw
        .replace(
            "fun main()",
            "fun read(inout peers: MutableList<Peer>): Int = peers[0].number()\nfun main()",
        )
        .replace("val peers =", "var peers =")
        .replace("val n = peers[0].number()", "val n = read(&peers)");
    let nested = raw
        .replace(
            "fun main()",
            "class Holder(val items: MutableList<Peer>)\nfun main()",
        )
        .replace(
            "val peers = mutableListOf(Peer(7))",
            "val holder = Holder(mutableListOf(Peer(7)))",
        )
        .replace("peers[0].number()", "holder.items[0].number()");
    for (label, raw, member_text) in [
        ("dynamic", dynamic, "peers[i].number()"),
        ("var", mutable, "peers[0].number()"),
        ("factory", factory, "peers[0].number()"),
        ("inout", inout, "peers[0].number()"),
        ("field", nested, "holder.items[0].number()"),
    ] {
        let project = format!("package app\n{raw}");
        for (root, path, text) in [
            ("single", "main.ko", raw.as_str()),
            ("src", "app/Main.ko", project.as_str()),
        ] {
            let mut sources = SourceMap::new();
            let source = sources.add_source(path, text).unwrap();
            let mut descriptors = vec![UnitSourceDescriptor::new(root, path, source)];
            let (mut names, mut env) = standard_environments();
            register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
            let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
            let names = snapshot.validated_names().expect("actual legal names");
            let sources = snapshot.sources();
            let inputs = snapshot.inputs();
            let [input] = inputs
                .iter()
                .filter(|r| r.source_id() == source)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one adjacent source")
            };
            assert_eq!(sources.source_text(source), Ok(text));
            let ast = input.parsed().ast();
            let raw = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
            assert!(
                raw.diagnostics().is_empty(),
                "{label} {root}: {:?}",
                raw.diagnostics()
            );
            complete_compilation_unit_types(sources, &inputs, names, &env, &raw).unwrap();
            let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &env, raw)
                .unwrap()
                .into_result()
                .expect("actual ordinary ownership");
            assert!(
                owned.diagnostics().is_empty() && owned.deferred().is_empty(),
                "{label} {root}: {:?} {:?}",
                owned.diagnostics(),
                owned.deferred()
            );
            let owned = owned.validate().expect("actual ordinary ownership");
            let view =
                owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned).unwrap();
            let names = names.names();
            let [main] = names
                .index()
                .declarations()
                .iter()
                .filter(|r| {
                    r.name() == "main"
                        && r.kind() == SymbolKind::Function
                        && r.name_span().source_id() == source
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual main")
            };
            let [member] = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    (sources.slice(node.span()) == Ok(member_text))
                        .then_some((UnitExpressionId::new(main.source_unit(), id), node.span()))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact adjacent source member")
            };
            let (lowered, events) = indexed_member_trace::observe(member, || {
                owned_unit_process_program(&view, main.id().into())
            });
            println!(
                "adjacent {label} {root} source={member:?} events={events:?} actual={:?}",
                lowered.as_ref().map(|(_, plan)| plan.function())
            );
            assert!(
                !events
                    .iter()
                    .any(|(_, _, stage)| *stage == "indexed-owner-subset-passed"),
                "{label} {root} unexpectedly acquired narrow lane: {events:?}"
            );
            if let Ok((program, plan)) = lowered {
                verify_program(&program).expect("other actual accepted family must verify");
                render_verified_program_with_entry_plan(&program, plan)
                    .expect("other actual accepted family must render");
            }
        }
    }
}
