//! Prepared partial resource coverage, using the parent module fixtures.
use super::*;

#[test]
fn prepared_partial_resource_refine_runs_both_real_arms_and_rejects_unsealed_tail() {
    use crate::native_tests::boxed_enum_tests::unit_source::SourceRejectionKind;
    use lang_frontend::name_resolution::SourceUnitInput;
    use std::process::Command;

    let text = r#"
class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own item: Guard): Unit { println("consume") }
fun run(flag: Boolean): Unit {
    val original = Guard("original")
    val unrelated = Guard("unrelated")
    if (flag) { sink(original) } else { println("retain") }
    println("join")
    return
}
fun main(): Unit {
    run(true)
    run(false)
}
"#;
    let opaque = text.replace("println(\"join\")", "effect()")
        + "\nfun effect(): Unit { println(\"join\") }";
    for (source, accepted) in [(text, true), (opaque.as_str(), false)] {
        let Err(rejection) = UnitSource::analyze("partial-refine.ko", source) else {
            panic!("ordinary authority must not accept partial resource");
        };
        let SourceRejectionKind::IncompleteBasicOwnership(recovery) = rejection.kind else {
            panic!(
                "expected exact resource-recovery boundary: {:?}",
                rejection.report.stages
            );
        };
        assert!(recovery.owned.diagnostics().is_empty());
        let id = recovery.parsed.source_id();
        let inputs = [SourceUnitInput::memory_document(id, &recovery.parsed)];
        let entry = recovery
            .names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|row| rejection.sources.slice(row.name_span()) == Ok("main"))
            .unwrap()
            .id();
        let directory = crate::native_tests::TestDirectory::create();
        let object = directory.join("partial.o");
        let result = crate::emit_native_prepared_resource_unit_object(
            &rejection.sources,
            &inputs,
            &recovery.names,
            &recovery.environment,
            &recovery.typed,
            &recovery.owned,
            entry,
            &object,
        );
        if !accepted {
            assert_eq!(
                result.unwrap_err().kind(),
                crate::NativeObjectErrorKind::BlockingDeferred
            );
            assert!(!object.exists());
            continue;
        }
        result.expect("explicit Refine dataflow/lowering and verification");
        let executable = directory.join("partial");
        let linked = Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        let run = Command::new(executable).output().unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(
            run.stdout,
            b"consume\noriginal\njoin\nunrelated\nretain\njoin\nunrelated\noriginal\n"
        );
    }
}
