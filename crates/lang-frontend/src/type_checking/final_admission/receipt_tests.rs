use super::complete_compilation_unit_types;
use crate::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

#[test]
fn unit_final_receipt_accepts_only_the_original_body_analysis() {
    let mut sources = SourceMap::new();
    let source = sources
        .add_source("main.ko", "package p\nfun answer(): Int = 42")
        .expect("unique source");
    let lexed = lex(&sources, source).expect("lex source");
    let parsed = parse_file(&sources, &lexed).expect("parse source");
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &parsed)];
    let (name_environment, type_environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).expect("index sources");
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
        .expect("resolve names")
        .validate()
        .expect("valid names");
    let analyze = || {
        check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
            .expect("check body types")
    };
    let original = analyze();
    let clone = original.clone();
    let receipt =
        complete_compilation_unit_types(&sources, &inputs, &names, &type_environment, &original)
            .expect("original analysis passes final type checking")
            .to_owned_receipt();
    drop(original);
    assert!(receipt.is_same_analysis(&clone));

    let fresh = analyze();
    assert!(!receipt.is_same_analysis(&fresh));
    let fresh_receipt =
        complete_compilation_unit_types(&sources, &inputs, &names, &type_environment, &fresh)
            .expect("fresh analysis passes final type checking in its own right")
            .to_owned_receipt();
    assert!(fresh_receipt.is_same_analysis(&fresh));
    assert!(!fresh_receipt.is_same_analysis(&clone));
}
