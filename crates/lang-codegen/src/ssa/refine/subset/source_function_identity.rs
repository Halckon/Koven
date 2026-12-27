//! Authenticate a planned ordinary callable against the actual modified declaration root.
use super::RefineBody;
use lang_frontend::{
    ast::ItemId,
    parser::{FunctionBody, FunctionForm, Item, NameMarker, ParsedFile},
    source::Span,
};

// The validated name index records the original root ItemId (including
// modifiers); planned declarations resolve that root's actual function item.
// Authenticate the same direct AST chain, name span and actual body.
pub(super) fn source_function_item(
    parsed: &ParsedFile,
    root: ItemId,
    declared_name: Span,
    expected_item: ItemId,
    expected_body: &RefineBody,
) -> Option<bool> {
    let (item, syntax, span) = crate::ssa::unit_lower::unwrap_modified(parsed, root).ok()?;
    let Item::Function {
        name: NameMarker::Present(name),
        extension_receiver,
        form: FunctionForm::Explicit { body, .. },
        ..
    } = syntax
    else {
        return None;
    };
    let same_body = match (body, expected_body) {
        (FunctionBody::Expression { expression, .. }, RefineBody::Expression(expected)) => {
            expression == *expected
        }
        (FunctionBody::Block(statement), RefineBody::Block(expected)) => statement == *expected,
        _ => false,
    };
    (item == expected_item
        && name == declared_name
        && span.source_id() == parsed.source_id()
        && same_body)
        .then_some(extension_receiver.is_some())
}

#[cfg(test)]
mod block_tests {
    use super::*;
    use lang_frontend::{lexer::lex, parser::parse_file, source::SourceMap};

    #[test]
    fn original_private_trim_roots_bind_their_exact_block_functions() {
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../lang-std/koven/text/text.ko"
        ));
        let mut sources = SourceMap::new();
        let id = sources.add_source("koven/text/text.ko", source).unwrap();
        let other_id = sources.add_source("other/text.ko", source).unwrap();
        let parsed = parse_file(&sources, &lex(&sources, id).unwrap()).unwrap();
        let other = parse_file(&sources, &lex(&sources, other_id).unwrap()).unwrap();
        let identity = |declaration: &str| {
            let [root] = parsed
                .roots()
                .iter()
                .copied()
                .filter(|root| {
                    let span = parsed.ast().items().get(*root).unwrap().span();
                    source[span.start()..span.end()].starts_with(declaration)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact trim root")
            };
            assert!(matches!(
                parsed.ast().items().get(root).unwrap().payload(),
                Item::Modified { .. }
            ));
            let (item, syntax, _) = crate::ssa::unit_lower::unwrap_modified(&parsed, root).unwrap();
            let Item::Function {
                name: NameMarker::Present(name),
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        ..
                    },
                ..
            } = syntax
            else {
                panic!("exact private trim body")
            };
            assert_ne!(root, item);
            assert_eq!(name.source_id(), id);
            (root, item, name, body)
        };
        let [a, b] = [
            "private fun textTrimStartOffset(",
            "private fun textTrimEndOffset(",
        ]
        .map(identity);
        for (root, item, name, body) in [a, b] {
            assert_eq!(
                source_function_item(&parsed, root, name, item, &RefineBody::Block(body)),
                Some(false)
            );
            assert_eq!(
                source_function_item(&other, root, name, item, &RefineBody::Block(body)),
                None
            );
        }
        let (root, item, name, body) = a;
        assert_eq!(
            source_function_item(&parsed, b.0, name, item, &RefineBody::Block(body)),
            None
        );
        assert_eq!(
            source_function_item(&parsed, root, name, b.1, &RefineBody::Block(body)),
            None
        );
        assert_eq!(
            source_function_item(&parsed, root, b.2, item, &RefineBody::Block(body)),
            None
        );
        assert_eq!(
            source_function_item(&parsed, root, name, item, &RefineBody::Block(b.3)),
            None
        );
    }
}
