// Exact original standalone f fixtures and separately derived callers for D10-R04.
const NODE_TEST: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-codegen/src/ssa/refine_subset_tests/scalar/owned_generic.rs"
));
const STRING_TEST: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-codegen/src/ssa/refine_subset_tests/scalar/string_concat_return.rs"
));

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Node,
    String,
}

impl Kind {
    pub(super) fn original(self) -> String {
        match self {
            Self::Node => {
                let source = NODE_TEST.split_once("fn ordinary_concrete_owner_return_preserves_actual_input_after_an_independent_entry_drop() {").unwrap().1;
                let encoded = source
                    .split_once("route(\"class Node {}")
                    .unwrap()
                    .1
                    .split_once("\");")
                    .unwrap()
                    .0;
                let original = format!("class Node {{}}{}", encoded.replace("\\n", "\n"));
                // Exact standalone 76 B SHA-256 b58df5aa97931f9ab9fe4c0abd2a9e5b116ff8e83c66886fcba1ce0c0bf22173.
                assert_eq!(original.len(), 76);
                original
            }
            Self::String => {
                let source = STRING_TEST.split_once("fn ordinary_string_concat_reads_owned_operands_before_their_exact_retirement() {").unwrap().1;
                let tail = source
                    .split_once("route(r#\"fun f(own unused:")
                    .unwrap()
                    .1
                    .split_once("\"#);")
                    .unwrap()
                    .0;
                let original = format!("fun f(own unused:{tail}");
                // Exact standalone 60 B SHA-256 41f08f1e69ae0583c74bf45788ef96bc25efda902a516af12c75ff8c65bfbc84.
                assert_eq!(original.len(), 60);
                original
            }
        }
    }
}
