//! Generic Map arguments must resolve to an existing, ordered canonical pair.
use super::*;
use crate::ssa::unit_plan::resolve_concrete_type;

#[test]
fn generic_map_arguments_preserve_constructor_key_and_value_and_resolve_nested_templates() {
    let mut sources = SourceMap::new();
    let (source, file) = parsed(
        &mut sources,
        "p/maps.ko",
        r#"package p
        fun <K : Hashable, V> readSize(items: Map<K, V>): Int = items.size
        fun <K : Hashable, V> writeSize(items: MutableMap<K, V>): Int = items.size
        fun <K : Hashable, V> nested(items: Map<K, List<V>>): Int = items.size
        fun entry(): Int {
            val a = mapOf<String, Int>()
            val b = mutableMapOf<String, Int>()
            val c = mapOf<String, List<Int>>()
            return readSize(a) + writeSize(b) + nested(c)
        }"#,
    );
    let inputs = [SourceUnitInput::new("root", "p/maps.ko", source, &file)];
    let (name_env, env) = standard_environments();
    let (names, typed, _) = analyze(&sources, &inputs, &name_env, &env);
    let types = typed.types().types();
    let key = types.builtin(BuiltinType::String).unwrap();
    let value = types.builtin(BuiltinType::Int).unwrap();
    let count = types.len();
    for (name, constructor) in [
        ("readSize", IntrinsicTypeConstructor::Map),
        ("writeSize", IntrinsicTypeConstructor::MutableMap),
        ("nested", IntrinsicTypeConstructor::Map),
    ] {
        let signature = typed
            .types()
            .signatures()
            .declaration(declaration(&names, name))
            .and_then(|s| s.callable())
            .unwrap();
        let parameter = &signature.parameters()[0];
        let k = signature.type_parameters()[0];
        let v = signature.type_parameters()[1];
        let resolve = |substitutions| {
            resolve_concrete_type(
                typed.types(),
                parameter.ty(),
                &substitutions,
                None,
                parameter.span(),
            )
        };
        let result = resolve(BTreeMap::from([(k, key), (v, value)]));
        if name == "nested" {
            let nested = types
                .get(result.expect("the published nested map resolves"))
                .cloned();
            let Some(UnitTypeKind::Intrinsic {
                constructor: actual,
                arguments,
            }) = nested
            else {
                panic!("nested map keeps its constructor");
            };
            assert_eq!((actual, arguments[0]), (constructor, key));
            assert_eq!(
                types.get(arguments[1]),
                Some(&UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::List,
                    arguments: vec![value],
                })
            );
            // `List<String>` 从未发布，lowering 不得自行创建。
            let error = resolve(BTreeMap::from([(k, key), (v, key)]))
                .expect_err("an unpublished nested value stays unsupported");
            assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
            assert_eq!(error.span, Some(parameter.span()));
            continue;
        }
        let expected = types
            .find(&UnitTypeKind::Intrinsic {
                constructor,
                arguments: vec![key, value],
            })
            .expect("canonical map published by frontend");
        assert_eq!(result.unwrap(), expected);
        for partial in [BTreeMap::from([(k, key)]), BTreeMap::from([(v, value)])] {
            let error = resolve(partial).expect_err("cannot infer a missing type argument");
            assert_eq!(error.kind, LoweringErrorKind::MissingFact);
            assert_eq!(error.span, Some(parameter.span()));
        }
    }
    assert_eq!(types.len(), count);
}
