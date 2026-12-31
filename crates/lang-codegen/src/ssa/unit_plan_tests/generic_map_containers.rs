//! E3: direct `K`/`V` substitution of generic `Map`/`MutableMap` template types.

use super::*;
use lang_frontend::type_checking::{UnitCallableSignature, UnitTypeId};

use crate::ssa::unit_plan::resolve_concrete_type;

fn callable(
    typed: &ValidatedCompilationUnitTypes,
    declaration: DeclarationId,
) -> &UnitCallableSignature {
    typed
        .types()
        .signatures()
        .declaration(declaration)
        .and_then(|signature| signature.callable())
        .expect("source callable signature")
}

fn canonical_map(
    typed: &ValidatedCompilationUnitTypes,
    constructor: IntrinsicTypeConstructor,
    key: UnitTypeId,
    value: UnitTypeId,
) -> Option<UnitTypeId> {
    typed.types().types().find(&UnitTypeKind::Intrinsic {
        constructor,
        arguments: vec![key, value],
    })
}

/// Both direct arguments resolve to the frontend's canonical concrete map; the arena is
/// never extended, a nested `List<V>` value resolves only when published (SPEC-1575) and a
/// missing substitution keeps reporting a missing fact.
#[test]
fn generic_map_direct_arguments_resolve_to_the_frontend_canonical_map() {
    for (container, constructor, intrinsic) in [
        ("Map", "mapOf", IntrinsicTypeConstructor::Map),
        (
            "MutableMap",
            "mutableMapOf",
            IntrinsicTypeConstructor::MutableMap,
        ),
    ] {
        let mut sources = SourceMap::new();
        let provider = format!(
            "package p\n\
             fun <K : Hashable, V> sizeOf(table: {container}<K, V>): Int = table.size\n\
             fun <K : Hashable, V> nested(table: {container}<K, List<V>>): Int = table.size"
        );
        let consumer = format!(
            "package q\nfun entry(): Int {{\n\
                 val table = {constructor}<String, Int>()\n\
                 val lists = {constructor}<String, List<Int>>()\n\
                 return p.sizeOf(table) + p.nested(lists)\n\
             }}"
        );
        let (p_source, p) = parsed(&mut sources, "p/provider.ko", &provider);
        let (q_source, q) = parsed(&mut sources, "q/consumer.ko", &consumer);
        let inputs = [
            SourceUnitInput::new("root", "p/provider.ko", p_source, &p),
            SourceUnitInput::new("root", "q/consumer.ko", q_source, &q),
        ];
        let (name_environment, environment) = standard_environments();
        let (names, typed, _owned) = analyze(&sources, &inputs, &name_environment, &environment);
        let types = typed.types().types();
        let int = types.builtin(BuiltinType::Int).unwrap();
        let string = types.builtin(BuiltinType::String).unwrap();
        let concrete = canonical_map(&typed, intrinsic, string, int)
            .expect("the call site publishes the canonical concrete map");
        let arena_len = types.len();

        let size = callable(&typed, declaration(&names, "sizeOf"));
        let parameters = size.type_parameters();
        let substitutions = BTreeMap::from([(parameters[0], string), (parameters[1], int)]);
        let table = &size.parameters()[0];
        let resolved = resolve_concrete_type(
            typed.types(),
            table.ty(),
            &substitutions,
            None,
            table.span(),
        );
        assert_eq!(resolved.unwrap(), concrete);
        assert_eq!(typed.types().types().len(), arena_len);

        let missing = BTreeMap::from([(parameters[0], string)]);
        let error = resolve_concrete_type(typed.types(), table.ty(), &missing, None, table.span())
            .expect_err("an unsubstituted value parameter is a missing fact");
        assert_eq!(error.kind, LoweringErrorKind::MissingFact);

        let nested = callable(&typed, declaration(&names, "nested"));
        let parameters = nested.type_parameters();
        let substitutions = BTreeMap::from([(parameters[0], string), (parameters[1], int)]);
        let lists = &nested.parameters()[0];
        let list_int = types
            .find(&UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::List,
                arguments: vec![int],
            })
            .expect("the call site publishes List<Int>");
        let resolved = resolve_concrete_type(
            typed.types(),
            lists.ty(),
            &substitutions,
            None,
            lists.span(),
        );
        assert_eq!(
            resolved.unwrap(),
            canonical_map(&typed, intrinsic, string, list_int)
                .expect("the call site publishes the nested map")
        );
        let unpublished = BTreeMap::from([(parameters[0], string), (parameters[1], string)]);
        let error =
            resolve_concrete_type(typed.types(), lists.ty(), &unpublished, None, lists.span())
                .expect_err("an unpublished nested value is never created by lowering");
        assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
        assert_eq!(typed.types().types().len(), arena_len);
    }
}
