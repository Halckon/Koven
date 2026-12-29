use super::*;

#[test]
fn accepts_copyable_elements_and_normalizes_nullable_results() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "get_or_null.ko",
        "value class Point(val coordinate: Int)\n\
         fun array(a: Array<Int>): Int? = a.getOrNull(-1)\n\
         fun list(b: List<Int?>): Int? = b.getOrNull(index = 2)\n\
         fun mutable(c: MutableList<Point>): Point? = c.getOrNull(0)\n\
         fun <T: Copyable> generic(d: List<T>, i: Int): T? = d.getOrNull(i)",
    );
    let inputs = [SourceUnitInput::new(
        "root",
        "get_or_null.ko",
        source,
        &file,
    )];
    let (name_env, type_env) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_env);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_env).unwrap();
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    assert_eq!(typed.container_get_or_nulls().len(), 4);
    let unit = source_unit(&names, source);
    let key = |text| UnitExpressionId::new(unit, expression_with_text(&sources, &file, text));
    let int = typed.types().builtin(BuiltinType::Int).unwrap();
    for (call, receiver, index, constructor, flattened) in [
        (
            "a.getOrNull(-1)",
            "a",
            "-1",
            IntrinsicTypeConstructor::Array,
            false,
        ),
        (
            "b.getOrNull(index = 2)",
            "b",
            "2",
            IntrinsicTypeConstructor::List,
            true,
        ),
        (
            "c.getOrNull(0)",
            "c",
            "0",
            IntrinsicTypeConstructor::MutableList,
            false,
        ),
        (
            "d.getOrNull(i)",
            "d",
            "i",
            IntrinsicTypeConstructor::List,
            false,
        ),
    ] {
        let fact = typed.container_get_or_null(key(call)).unwrap();
        assert_eq!(fact.expression(), key(call));
        assert_eq!(fact.receiver(), key(receiver));
        assert_eq!(fact.position().index(), Some(key(index)));
        assert_eq!(typed.expression_type(key(index)), Some(int));
        assert_eq!(
            typed.expression_type(fact.receiver()),
            Some(fact.container_type())
        );
        assert!(matches!(
            typed.types().get(fact.container_type()),
            Some(UnitTypeKind::Intrinsic { constructor: actual, arguments })
                if *actual == constructor && arguments == &[fact.element_type()]
        ));
        assert_eq!(
            typed.expression_type(fact.expression()),
            Some(fact.result_type())
        );
        assert_eq!(
            typed.expression_category(fact.expression()),
            Some(ExpressionCategory::Temporary)
        );
        if flattened {
            assert_eq!(fact.result_type(), fact.element_type());
            assert_eq!(
                typed.types().get(fact.result_type()),
                Some(&UnitTypeKind::Nullable(int))
            );
        } else {
            assert_eq!(
                typed.types().get(fact.result_type()),
                Some(&UnitTypeKind::Nullable(fact.element_type())),
            );
        }
    }
    assert!(typed.validate().is_ok());
}

#[test]
fn rejects_move_only_elements_and_invalid_call_arguments_without_publishing_a_fact() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "get_or_null_invalid.ko",
        "class Resource(val id: Int)
\
         fun concrete(rows: Array<Resource>): Unit { rows.getOrNull(0) }
\
         fun optional(rows: List<Resource?>): Unit { rows.getOrNull(0) }
\
         fun <T> unbounded(rows: MutableList<T>): Unit { rows.getOrNull(0) }
\
         fun signs(rows: List<Int>, i: Long): Unit {
\
             rows.getOrNull(i)
\
             rows.getOrNull()
\
             rows.getOrNull(0, 1)
\
             rows.getOrNull(wrong = 0)
\
             rows.getOrNull(&i)
\
             rows.getOrNull<Int>(0)
\
             val bare = rows.getOrNull
\
         }",
    );
    let inputs = [SourceUnitInput::new(
        "root",
        "get_or_null_invalid.ko",
        source,
        &file,
    )];
    let (name_env, type_env) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_env);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_env).unwrap();
    let codes: Vec<_> = typed
        .diagnostics()
        .iter()
        .map(|item| item.code().to_string())
        .collect();
    assert_eq!(
        codes,
        [
            "L0136", "L0136", "L0136", "L0084", "L0121", "L0121", "L0120", "L0122", "L0091",
            "L0130"
        ],
        "{:?}",
        typed.diagnostics()
    );
    assert!(typed.container_get_or_nulls().is_empty());
}

#[test]
fn invalid_get_or_null_calls_isolate_breaks_after_a_diverging_receiver() {
    for (call, call_error) in [
        ("getOrNull<Int>(break)", "L0091"),
        ("getOrNull(0, break)", "L0121"),
    ] {
        let text = format!(
            "fun makeList(n: Int): MutableList<Int> = mutableListOf<Int>()\n\
             fun dead(): Int {{ loop {{ val x = makeList(return 1).{call} }} }}\n\
             fun live(): Int {{ loop {{ val x = makeList(0).{call} }} }}"
        );
        let mut sources = SourceMap::new();
        let name = "get_or_null_rejected_flow.ko";
        let (source, file) = parsed(&mut sources, name, &text);
        let (name_env, type_env) = standard_environments();
        for input in [
            SourceUnitInput::memory_document(source, &file),
            SourceUnitInput::new("root", name, source, &file),
        ] {
            let inputs = [input];
            let names = validated_names(&sources, &inputs, &name_env);
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_env).unwrap();
            let codes: Vec<_> = typed
                .diagnostics()
                .iter()
                .map(|item| item.code().to_string())
                .collect();
            // The reachable break still makes live() require a return value.
            assert_eq!(codes, [call_error, call_error, "L0088"], "{text}");
            assert!(typed.container_get_or_nulls().is_empty());
        }
    }
}

#[test]
fn leaves_a_user_defined_method_with_the_same_name_in_ordinary_dispatch() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "get_or_null_user.ko",
        "class Custom { fun getOrNull(index: Int): Int = index }
\
         fun lookup(custom: Custom): Int = custom.getOrNull(index = 1)",
    );
    let inputs = [SourceUnitInput::new(
        "root",
        "get_or_null_user.ko",
        source,
        &file,
    )];
    let (name_env, type_env) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_env);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_env).unwrap();
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    assert!(typed.container_get_or_nulls().is_empty());
    let call = UnitExpressionId::new(
        source_unit(&names, source),
        expression_with_text(&sources, &file, "custom.getOrNull(index = 1)"),
    );
    assert_eq!(
        typed.expression_type(call),
        typed.types().builtin(BuiltinType::Int)
    );
}
