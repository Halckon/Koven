//! Exact ordinary nested closure application oracle.
mod native;

use super::*;
use lang_frontend::{
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    source::SourceMap,
    type_checking::{UnitItemId, check_compilation_unit_types, standard_environments},
};
#[test]
fn ordinary_exact_nested_callable_uses_standard_unit_plan_and_reader() {
    let text = r#"fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, flags: List<Int>) {
            var f: move () -> Unit = move {}
            for (_ in flags) {
                val marker = 1
                val g: () -> Unit = { read(xs) }
                f = move { val keep = marker
val ignored = g() }
            }
            val used = f()
        }"#;
    assert_eq!(text.len(), 345);
    let text = format!(
        "{text}\nfun main(): Unit {{ val empty = listOf<Int>(); run(listOf(1), empty); val rounds = listOf(1, 2); run(listOf(2), rounds) }}"
    );
    for (rooted, bad, near) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (false, false, true),
    ] {
        let mut sources = SourceMap::new();
        let fixture = if near {
            text.replace("val used = f()", "val extra = listOf(7); val used = f()")
        } else {
            text.clone()
        };
        let file = sources
            .add_source("scoped-nested.ko", fixture.as_str())
            .unwrap();
        let parsed = lang_frontend::parser::parse_file(
            &sources,
            &lang_frontend::lexer::lex(&sources, file).unwrap(),
        )
        .unwrap();
        let mut inputs = vec![if rooted {
            SourceUnitInput::new("root", "scoped-nested.ko", file, &parsed)
        } else {
            SourceUnitInput::memory_document(file, &parsed)
        }];
        let foreign;
        if bad {
            let id = sources.add_source("z/bad.ko", "package z\nfun identity(own item: String): String = item\nfun bad(item: String): Unit { val rejected = identity(item) }").unwrap();
            foreign = lang_frontend::parser::parse_file(
                &sources,
                &lang_frontend::lexer::lex(&sources, id).unwrap(),
            )
            .unwrap();
            inputs.push(SourceUnitInput::new("root", "z/bad.ko", id, &foreign));
        }
        let (name_env, env) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &env)
            .unwrap()
            .validate()
            .unwrap();
        let owner_row = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|row| sources.slice(row.name_span()) == Ok("run"))
            .unwrap();
        let owner = owner_row.id();
        let source = owner_row.source_unit();
        let selected = lang_frontend::ownership_checking::check_compilation_unit_ownership(
            &sources, &inputs, &names, &env, &typed,
        )
        .unwrap();
        let item = UnitItemId::new(source, owner_row.root());
        if bad || near {
            assert!(!selected.requires_named_owned_body(item));
            assert!(
                selected
                    .diagnostics()
                    .iter()
                    .any(|row| row.code().to_string() == "L0164")
            );
            if bad {
                assert!(
                    selected
                        .diagnostics()
                        .iter()
                        .any(|row| row.code().to_string() == "L0133")
                );
            }
            assert!(selected.validate().is_err());
            continue;
        }
        assert!(selected.requires_named_owned_body(item));
        let receipt = selected.scoped_nested_callable(item).unwrap();
        let (_, _, _, _, _, reader) = receipt.authenticated(typed.types(), owner, item).unwrap();
        assert!(
            selected
                .scoped_nested_callable(UnitItemId::new(
                    source,
                    names.names().index().declarations()[reader.index()].root(),
                ))
                .is_none()
        );
        let main = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|row| sources.slice(row.name_span()) == Ok("main"))
            .unwrap()
            .id();
        let selected = selected.validate().unwrap();
        let view = lang_frontend::ownership_checking::owned_compilation_unit_view(
            &sources, &inputs, &names, &env, &typed, &selected,
        )
        .unwrap();
        let (program, entry) = super::super::lower_owned_unit_with_entry(&view, main).unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        use crate::ssa::model::Operation;
        let calls = |id| {
            module
                .function(id)
                .unwrap()
                .instructions
                .iter()
                .filter_map(|op| match op.operation {
                    Operation::DirectCall { callee, .. } => Some(callee),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let main_calls = calls(entry);
        let [zero, two] = main_calls.as_slice() else {
            panic!("both real run calls");
        };
        assert_eq!(zero, two);
        let mut child_thunks = module
            .function(*zero)
            .unwrap()
            .instructions
            .iter()
            .filter_map(|op| match op.operation {
                Operation::ClosureConstruct { thunk, .. } if !calls(thunk).is_empty() => {
                    Some(thunk)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        child_thunks.sort_unstable();
        child_thunks.dedup();
        let [child] = child_thunks.as_slice() else {
            panic!("g is the unique concrete reader thunk");
        };
        let reader_calls = calls(*child);
        let [callee] = reader_calls.as_slice() else {
            panic!("actual reader route");
        };
        assert_ne!(*callee, *zero);
        assert!(module.function(*callee).is_some());
        let run = module.function(*zero).unwrap();
        let mut wrapper_types = run
            .instructions
            .iter()
            .filter_map(|op| match &op.operation {
                Operation::ClosureConstruct {
                    closure, captures, ..
                } if matches!(
                    captures.as_slice(),
                    [
                        crate::ssa::model::ClosureCaptureOperand::Owned(_),
                        crate::ssa::model::ClosureCaptureOperand::Owned(_)
                    ]
                ) =>
                {
                    Some(*closure)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        wrapper_types.sort_unstable();
        wrapper_types.dedup();
        let [wrapper] = wrapper_types.as_slice() else {
            panic!("one actual wrapper type");
        };
        native::assert_native_lifetimes(&program, entry, *callee, *wrapper, rooted);
        assert_ne!(owner, reader);
    }
}
