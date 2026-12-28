//! Source-matched first-gate observation for the exact reproduced projection
//! failure. The strict original default-route/physical oracle remains separate.
use super::{UnitSource, observe, original};
use crate::ssa::{
    LoweringErrorKind, model::Origin, refine::n09_scalar_probe, verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{LoanKind, OwnershipBindingKind, UnitLoanTarget},
    type_checking::{
        Copyability, NominalKind, ParameterMode, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallTarget, UnitExpressionId, UnitTypeKind,
    },
};

const SOURCE: &str = "package test\nclass Resource {}\nvalue class Holder(val resource: Resource)\nfun inspect(resource: Resource): Unit {}\nfun entry(own holder: Holder): Unit {\nval result = inspect(holder.resource)\n}";

#[test]
#[ignore = "actual ordinary entry gate observation; not a successful projection route or native acceptance"]
fn original_owned_value_class_projection_observes_actual_entry_gate() {
    const PATH: &str = "test/projection.ko";
    assert_eq!(
        original(PATH)
            .lines()
            .map(str::trim_start)
            .collect::<Vec<_>>()
            .join("\n"),
        SOURCE
    );
    for (layout, analyzed) in [
        ("memory", UnitSource::analyze(PATH, SOURCE)),
        ("rooted", UnitSource::analyze_rooted(PATH, SOURCE)),
    ] {
        let unit = analyzed.expect("original legal frontend");
        unit.assert_frontend_clean();
        let entry = unit.declaration("entry", SymbolKind::Function);
        let inspect = unit.declaration("inspect", SymbolKind::Function);
        let scope = unit.declaration_span(entry);
        let source = unit.names().names().index().declarations()[entry.index()].source_unit();
        assert_eq!(unit.sources().source_text(scope.source_id()), Ok(SOURCE));
        let expressions = unit.parsed().ast().expressions();
        let exact = |text| {
            let [id] = expressions
                .iter()
                .filter_map(|(id, row)| {
                    let span = row.span();
                    (span.source_id() == scope.source_id()
                        && scope.start() <= span.start()
                        && span.end() <= scope.end()
                        && unit.sources().slice(span) == Ok(text))
                    .then_some(id)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact authored expression {text}")
            };
            UnitExpressionId::new(source, id)
        };
        let call = exact("inspect(holder.resource)");
        let argument = exact("holder.resource");
        let receiver = exact("holder");
        let argument_span = expressions.get(argument.expression()).unwrap().span();
        let receiver_span = expressions.get(receiver.expression()).unwrap().span();
        let [reference] = unit.names().names().references_at(source, receiver_span) else {
            panic!("one source receiver reference")
        };
        let UnitReferenceTarget::Symbol(root) = reference.target() else {
            panic!("actual source owner")
        };
        let root = *root;
        let typed = unit.types();
        let owned = unit.ownership();
        let [formal] = typed
            .signatures()
            .declaration(entry)
            .unwrap()
            .callable()
            .unwrap()
            .parameters()
        else {
            panic!("owned Holder formal")
        };
        assert_eq!(
            (formal.symbol(), formal.mode()),
            (Some(root), ParameterMode::Value)
        );
        assert_eq!(owned.binding_kind(root), Some(OwnershipBindingKind::Owned));
        assert_eq!(typed.symbol_type(root), Some(formal.ty()));
        assert_eq!(typed.expression_type(receiver), Some(formal.ty()));
        assert_eq!(typed.copyability(formal.ty()), Copyability::MoveOnly);
        let holder = unit.declaration("Holder", SymbolKind::Classifier);
        assert!(matches!(typed.types().get(formal.ty()),
            Some(UnitTypeKind::Nominal {declaration, arguments})
                if *declaration == holder && arguments.is_empty()));
        let nominal = typed
            .signatures()
            .declaration(holder)
            .unwrap()
            .nominal()
            .unwrap();
        assert_eq!(nominal.kind(), NominalKind::ValueClass);
        assert_eq!(nominal.ty(), formal.ty());
        assert!(nominal.type_parameters().is_empty());
        let [field] = nominal.fields() else {
            panic!("one canonical Holder field")
        };
        assert_eq!(field.symbol().source_unit(), source);
        assert_eq!(unit.sources().slice(field.span()), Ok("resource"));

        let [borrowed] = typed
            .signatures()
            .declaration(inspect)
            .unwrap()
            .callable()
            .unwrap()
            .parameters()
        else {
            panic!("Borrow Resource formal")
        };
        assert_eq!(borrowed.mode(), ParameterMode::Borrow);
        let resource = unit.declaration("Resource", SymbolKind::Classifier);
        assert!(matches!(typed.types().get(borrowed.ty()),
            Some(UnitTypeKind::Nominal {declaration, arguments})
                if *declaration == resource && arguments.is_empty()));
        assert_eq!(typed.copyability(borrowed.ty()), Copyability::MoveOnly);
        assert_eq!(field.ty(), borrowed.ty());
        assert_eq!(typed.expression_type(argument), Some(borrowed.ty()));

        let projection = typed.aggregate_projection(argument).unwrap();
        assert_eq!(
            projection.receiver(),
            UnitAggregateProjectionReceiver::Expression(receiver)
        );
        assert_eq!(projection.kind(), UnitAggregateProjectionKind::Field);
        assert_eq!(projection.expression(), argument);
        assert_eq!(
            (projection.field(), projection.ty()),
            (field.symbol(), borrowed.ty())
        );
        let desc = typed.call(call).unwrap();
        assert_eq!(desc.target(), UnitCallTarget::Declaration(inspect));
        let args = desc.source_arguments(unit.parsed()).unwrap();
        let [arg] = args.as_slice() else {
            panic!("one source operand")
        };
        assert_eq!(arg.value, argument.expression());
        assert!(arg.mode_marker.is_none());
        let [mapping] = desc.arguments() else {
            panic!("one actual parameter mapping")
        };
        assert_eq!(
            (
                mapping.argument_index(),
                mapping.parameter_index(),
                mapping.mode(),
                mapping.parameter_type()
            ),
            (0, 0, ParameterMode::Borrow, borrowed.ty())
        );

        let [loan] = owned.loans() else {
            panic!("one actual source loan")
        };
        assert_eq!(
            (loan.call(), loan.argument(), loan.kind()),
            (call, argument, LoanKind::Shared)
        );
        assert!(
            matches!(loan.target(),UnitLoanTarget::Place(place) if place.root()==root && place.as_field_path()==Some(&[projection.field()]))
        );
        assert!(owned.call_argument_completed(argument));
        assert!(owned.call_site_was_entered(call));
        assert_eq!(owned.call_may_dispatch(call), Some(true));

        // Reuse the existing source+unit+span matched private capture of
        // real entry/subset/route decisions. Its optional borrow-binding
        // frontier is deliberately empty here: the receiver is a formal,
        // not a new borrow-val. No admission gate is invoked twice.
        let ((lowered, completed), rows) =
            n09_scalar_probe::observe(scope, source, SOURCE, root, argument, || {
                observe(|| unit.lower_entry(entry))
            });
        println!(
            "owned-projection gate {layout} scope={scope:?} argument={argument:?}/{argument_span:?} source={source:?} root={root:?} actual-visited={rows:?} completed={completed:?}"
        );
        assert!(rows.bindings.is_empty());
        let chosen = match rows.entry.as_slice() {
            [false] => {
                assert!(rows.route.is_empty() && rows.subset.is_empty());
                "legacy-no-refine-entry"
            }
            [true] => {
                let [route] = rows.route.as_slice() else {
                    panic!("one actual selected entry route")
                };
                assert!(
                    matches!(*route, "refine" | "compatibility"),
                    "unexpected special or forced route: {route}"
                );
                let [((_, _, accepted), _)] = rows.subset.as_slice() else {
                    panic!(
                        "ordinary entry has no unique observed subset; first rejecting gate remains unclassified"
                    )
                };
                assert_eq!(
                    *route,
                    if *accepted { "refine" } else { "compatibility" },
                    "ordinary subset and selected route disagree; no inferred fallback"
                );
                *route
            }
            _ => panic!("entry gate not uniquely observed; actual location remains unclassified"),
        };
        for ((signature, body, accepted), visited) in &rows.subset {
            println!(
                "owned-projection {layout} signature={signature} body={body} accepted={accepted} loop/temporary/drops/family={visited:?}"
            );
            if !signature || !body {
                assert!(!accepted && visited.iter().all(Option::is_none));
            }
        }

        match lowered {
            Err(error) => {
                assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
                assert_eq!(error.span, Some(argument_span));
                assert!(
                    !completed
                        .values()
                        .any(|rows| rows
                            .iter()
                            .any(|(_, start, end)| (*start, *end) == (scope.start(), scope.end()))),
                    "entry must not be counted as a completed callback after failure"
                );
                println!(
                    "owned-projection {layout} actual-rejection={error:?} from {:?}; completion deferred",
                    unit.sources().slice(argument_span)
                );
            }
            Ok((program, id)) => {
                // A later repair must be actually emitted and verified;
                // the historical strict physical oracle must pass separately.
                verify_program(&program).unwrap();
                crate::llvm::render_verified_program(&program).unwrap();
                let function = program.module(id.module()).unwrap().function(id).unwrap();
                assert_eq!(function.origin, Origin::Source(scope));
                let key = (function.name.clone(), scope.start(), scope.end());
                let routes = completed
                    .iter()
                    .filter_map(|(&route, items)| items.contains(&key).then_some(route))
                    .collect::<Vec<_>>();
                assert_eq!(
                    routes,
                    [chosen],
                    "actual completed function route must match the observed entry decision"
                );
                println!(
                    "owned-projection {layout} actual-verified route={routes:?} function={id:?}"
                );
            }
        }
    }
}
