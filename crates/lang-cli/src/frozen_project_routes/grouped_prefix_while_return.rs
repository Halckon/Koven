//! D10-R14 actual default Project observation of the retained native fixture.
//! The native test uses the default path; its source, output and actual Project oracle stay fixed.
use super::{Case, HEADER, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{IncomingRole, ProjectRoute, ProjectSourceRole};
use lang_frontend::type_checking::UnitCallableTarget;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const ORIGINAL: &str = include_str!("../../../lang-codegen/src/native_return_control_tests.rs");
const SELECTOR: &str = concat!(
    "#[test]\n",
    "fn grouped_call_argument_while_return_uses_the_same_prefix_owner() {"
);

#[test]
#[ignore = "D10-R14 opt-in exact grouped-prefix-while native source through actual default Project"]
fn original_grouped_prefix_while_return_observes_same_object_native() {
    assert_eq!(ORIGINAL.matches(SELECTOR).count(), 1);
    let body = ORIGINAL.split_once(SELECTOR).unwrap().1;
    let fixture = body.split_once("let source = r#\"").unwrap().1;
    let (raw, test_tail) = fixture.split_once("\"#;").unwrap();
    let test_tail = test_tail.split_once("#[test]").unwrap().0;
    // Pin the native test to the exact default-path call and output assertion.
    // A wrapper, ignored selector or renamed entry cannot satisfy this witness.
    assert_eq!(
        test_tail.trim(),
        r#"assert_success(
        &emit_link_and_run("grouped-argument-while-return.ko", source, "main"),
        b"outer loan\ndone\n",
    );
}"#
    );
    // Exact old native raw source 337B b29bf7509675cedd2df769a80d94d9a2fcaabdd30657cbc63925f9c79fe98142.
    // Only the existing package app header is prepended, 349B 7fa57a4045af73777cac35f9c3c6e1bf42c1191eab5920fcfe320c4e38828503.
    let expected = b"outer loan\ndone\n";
    assert_eq!(raw.len(), 337);
    assert_eq!(expected.len(), 16);
    let sha = |bytes: &[u8]| -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    assert_eq!(
        sha(raw.as_bytes()),
        "b29bf7509675cedd2df769a80d94d9a2fcaabdd30657cbc63925f9c79fe98142"
    );
    assert_eq!(
        sha(&[HEADER, raw.as_bytes()].concat()),
        "7fa57a4045af73777cac35f9c3c6e1bf42c1191eab5920fcfe320c4e38828503"
    );
    assert_eq!(
        sha(expected),
        "e1dc8929ae843adce41090368259c283cfd0ce65382d089a87d05efdf2a4553a"
    );
    observe_grouped_prefix(
        raw,
        expected,
        "d10-r14-grouped-prefix-while-return",
        "d10-r14-grouped-prefix",
    );
}

#[test]
#[ignore = "D10-R14 exact double-output grouped-prefix-while source through actual default Project"]
fn double_output_grouped_prefix_while_return_observes_same_object_native() {
    const TWICE: &str = concat!(
        "#[test]\n",
        "fn grouped_call_argument_while_return_prints_same_prefix_twice() {"
    );
    let raw_source = |selector: &str| {
        assert_eq!(ORIGINAL.matches(selector).count(), 1);
        let body = ORIGINAL.split_once(selector).unwrap().1;
        let fixture = body.split_once("let source = r#\"").unwrap().1;
        fixture.split_once("\"#;").unwrap()
    };
    let (original, _) = raw_source(SELECTOR);
    let (raw, test_tail) = raw_source(TWICE);
    assert_eq!(original.matches("println(text)").count(), 1);
    assert_eq!(
        raw,
        original.replace("println(text)", "println(text); println(text)")
    );
    let test_tail = test_tail.split_once("#[test]").unwrap().0;
    assert_eq!(
        test_tail.trim(),
        r#"assert_success(
        &emit_link_and_run("grouped-argument-while-return-twice.ko", source, "main"),
        b"outer loan\nouter loan\ndone\n",
    );
}"#
    );
    let expected = b"outer loan\nouter loan\ndone\n";
    assert_eq!(raw.len(), 352);
    assert_eq!(expected.len(), 27);
    let sha = |bytes: &[u8]| -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    assert_eq!(
        sha(raw.as_bytes()),
        "b78ee87c877094ab57ce8a4935a683a588be23fb233906085a5b775e09b9a316"
    );
    assert_eq!(
        sha(&[HEADER, raw.as_bytes()].concat()),
        "5123ec57ed9bd7573607d2e223eb899c22ad3a705e4c3e576e346b367b114a40"
    );
    assert_eq!(
        sha(expected),
        "f37efd5f4647161a9b980b642d6da6387294ae7f3f97054630f8747ac407c0a3"
    );
    observe_grouped_prefix(
        raw,
        expected,
        "d10-r14-grouped-prefix-while-return-twice",
        "d10-r14-grouped-prefix-twice",
    );
}

fn observe_grouped_prefix(raw: &str, expected: &[u8], name: &'static str, prefix: &str) {
    let (receipt, actual) = observe_actual_case(
        Case {
            name,
            original: raw.as_bytes(),
            expected,
        },
        prefix,
    );
    let text = &receipt.entry_source_text;
    assert_eq!(text.as_bytes(), [HEADER, raw.as_bytes()].concat());

    // Independently derive each authored extent from the immutable raw source,
    // not the emitted Function name, row order or an inferred route.
    let starts = ["fun consume(", "fun work(", "fun main("].map(|marker| {
        assert_eq!(text.matches(marker).count(), 1);
        text.find(marker).unwrap()
    });
    let row = |index: usize| {
        let start = starts[index];
        let end = start
            + text[start..starts.get(index + 1).copied().unwrap_or(text.len())]
                .trim_end()
                .len();
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                row.origin.source_id() == receipt.entry_source
                    && row.origin.start() == start
                    && row.origin.end() == end
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual function for original span {start}..{end}")
        };
        let source = row.source.as_ref().expect("actual source identity");
        assert!(!row.synthetic_origin);
        assert_eq!(source.role, ProjectSourceRole::Ordinary);
        assert_eq!(source.source_unit, receipt.entry_source_unit);
        assert_eq!(source.source_item.source_unit(), receipt.entry_source_unit);
        assert_eq!(source.owner_root, source.source_item);
        assert_eq!(source.owner_span, row.origin);
        assert_eq!(source.lowering_span, row.origin);
        assert!(source.lambda.is_none());
        assert!(source.type_arguments.is_empty() && source.callable_arguments.is_empty());
        assert!(source.static_self.is_none());
        assert!(matches!(
            source.callable,
            UnitCallableTarget::Declaration(_)
        ));
        row
    };
    let [consume, work, main] = [row(0), row(1), row(2)];
    assert_ne!(physical(consume), physical(work));
    assert_ne!(physical(work), physical(main));
    assert_ne!(physical(consume), physical(main));
    assert_eq!(main.id, receipt.codegen.entry);
    let [consume_source, work_source, main_source] =
        [consume, work, main].map(|row| row.source.as_ref().unwrap());
    assert_eq!(
        main_source.callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_ne!(consume_source.callable, work_source.callable);
    assert_ne!(consume_source.callable, main_source.callable);
    assert_ne!(work_source.callable, main_source.callable);
    assert_eq!(
        [consume_source, work_source, main_source]
            .map(|source| source.source_token)
            .into_iter()
            .collect::<BTreeSet<_>>()
            .len(),
        3
    );
    for row in [consume, work, main] {
        assert_eq!(row.route, ProjectRoute::Refine);
        assert_eq!(actual.by_id[&physical(row)], Route::Refine);
    }
    assert_eq!(
        actual.counts,
        std::collections::BTreeMap::from([(Route::Refine, 3)])
    );

    // The two early-return invocations must not reach consume at runtime;
    // the third executes the one authored dispatch. Preserve exact actual
    // source callsites and real generated incoming edges, independent of
    // textual output (which is already checked against the same executable).
    assert!(main.incoming.is_empty());
    // The reducer also checks block and role; one instruction ordinal
    // may not masquerade as two independent callsites in this caller.
    assert_eq!(
        work.incoming
            .iter()
            .map(|edge| (edge.caller, edge.instruction))
            .collect::<BTreeSet<_>>()
            .len(),
        3
    );
    let mut incoming = work
        .incoming
        .iter()
        .map(|edge| {
            assert_eq!(edge.caller, main.id);
            assert_eq!(edge.role, IncomingRole::DirectCall);
            assert_eq!(edge.origin.source_id(), receipt.entry_source);
            &text[edge.origin.start()..edge.origin.end()]
        })
        .collect::<Vec<_>>();
    incoming.sort_unstable();
    assert_eq!(
        incoming,
        [
            "work(false, false)",
            "work(true, false)",
            "work(true, true)"
        ]
    );
    let [edge] = consume.incoming.as_slice() else {
        panic!("one actual authored consume dispatch")
    };
    assert_eq!(edge.caller, work.id);
    assert_eq!(edge.role, IncomingRole::DirectCall);
    assert_eq!(edge.origin.source_id(), receipt.entry_source);
    assert_eq!(
        &text[edge.origin.start()..edge.origin.end()],
        r#"consume(("outer" + " loan"), if (outer) {
        while (flag) { return }
        return
    } else { true })"#
    );
    // Each exact Project requires all three real emitted procedures
    // on Refine, in addition to its original same-object stdout/entry checks.
    println!(
        "D10-R14 grouped actual source routes consume={:?} work={:?} main={:?}; inventory={:?}",
        actual.by_id[&physical(consume)],
        actual.by_id[&physical(work)],
        actual.by_id[&physical(main)],
        actual.counts
    );
}
