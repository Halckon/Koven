//! Actual source-qualified named-receipt caller/callee route identity assertions.
use crate::ssa::model::{FunctionId, Operation, Origin, Program};
use lang_frontend::{
    name_resolution::{SymbolKind, ValidatedCompilationUnitNames},
    parser::{Item, NameMarker, ParsedFile},
    type_checking::{
        BuiltinType, UnitCallTarget, UnitCallableTarget, UnitExpressionId,
        ValidatedCompilationUnitTypes,
    },
};

pub(super) fn assert_exact_named_routes(
    names: &ValidatedCompilationUnitNames,
    typed: &ValidatedCompilationUnitTypes,
    parsed: &ParsedFile,
    program: &Program,
    entry: FunctionId,
    routes: &[String],
    caller_refined: bool,
) {
    let index = names.names().index();
    let ast = parsed.ast();
    let authored = |name| {
        let [declaration] = index
            .declarations()
            .iter()
            .filter(|row| {
                row.name() == name
                    && row.kind() == SymbolKind::Function
                    && index.source_units()[row.source_unit().index()].source_id()
                        == parsed.source_id()
                    && parsed.roots().contains(&row.root())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual source declaration {name}");
        };
        let node = ast.items().get(declaration.root()).unwrap();
        let Item::Function {
            name: NameMarker::Present(marker),
            ..
        } = node.payload()
        else {
            panic!("original function declaration");
        };
        assert_eq!(*marker, declaration.name_span());
        assert_eq!(node.span().source_id(), parsed.source_id());
        (declaration, node.span())
    };
    let (run, caller_span) = authored("run");
    let (inspect, callee_span) = authored("inspect");
    assert_eq!(run.source_unit(), inspect.source_unit());
    let signature = typed
        .types()
        .signatures()
        .declaration(inspect.id())
        .unwrap()
        .callable()
        .unwrap();
    assert_eq!(
        signature.target(),
        UnitCallableTarget::Declaration(inspect.id())
    );
    let expected_callee = match typed.types().types().get(signature.return_type()) {
        Some(lang_frontend::type_checking::UnitTypeKind::Builtin(BuiltinType::Int)) => true,
        Some(lang_frontend::type_checking::UnitTypeKind::Builtin(BuiltinType::Boolean)) => false,
        other => panic!("unexpected authored named-callee result {other:?}"),
    };
    assert!(
        !caller_refined || expected_callee,
        "positive caller uses the actual Int callee"
    );
    let module = program.module(entry.module()).unwrap();
    let caller = module.function(entry).unwrap();
    assert_eq!(caller.origin, Origin::Source(caller_span));
    let [callee] = module
        .functions
        .iter()
        .filter(|row| row.origin == Origin::Source(callee_span))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual source-qualified inspect instance");
    };
    assert_ne!(caller.id(), callee.id());

    // Every actual authored inspect call in run must dispatch to this exact
    // FunctionId. This also keeps the two-call negative honest.
    let expected_calls: Vec<_> = ast
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            let span = node.span();
            (span.source_id() == caller_span.source_id()
                && span.start() >= caller_span.start()
                && span.end() <= caller_span.end()
                && typed
                    .types()
                    .call(UnitExpressionId::new(run.source_unit(), id))
                    .is_some_and(|row| row.target() == UnitCallTarget::Declaration(inspect.id())))
            .then_some(span)
        })
        .collect();
    assert!(!expected_calls.is_empty());
    let actual_calls: Vec<_> = caller
        .instructions
        .iter()
        .filter_map(|row| match row.operation {
            Operation::DirectCall { callee: actual, .. } => {
                assert_eq!(actual, callee.id());
                Some(row.origin.span())
            }
            _ => None,
        })
        .collect();
    // Arena allocation order is not a source execution-order contract.
    let sorted = |mut spans: Vec<lang_frontend::source::Span>| {
        spans.sort_by_key(|span| (span.start(), span.end()));
        spans
    };
    assert_eq!(sorted(actual_calls), sorted(expected_calls));

    assert_eq!(routes.contains(&caller.name), caller_refined, "{routes:?}");
    assert_eq!(routes.contains(&callee.name), expected_callee, "{routes:?}");
    assert_eq!(
        routes.len(),
        usize::from(caller_refined) + usize::from(expected_callee),
        "exact actual named route set: {routes:?}"
    );
}
