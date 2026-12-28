//! Strict ordinary Refine proof for the original nested Map field and
//! Packet child in both canonical source graphs. Not a CLI/Project bridge.
//! The prior measured legacy preflight rejection remains recorded in its
//! diagnostic ancestor; this test requires actual successful lowering.
use super::{observe, register_standard};
use crate::{
    native::owned_unit_process_program,
    ssa::{
        model::{EntityId, LoanKind as SsaLoanKind, Operation, Origin},
        refine::n09_scalar_probe,
        verify::verify_program,
    },
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        BorrowBindingStorage, ConstructionDeliveryKind, LoanKind, UnitDropPoint, UnitLoanTarget,
        UnitValueDeliveryKind, owned_compilation_unit_view,
    },
    parser::{BinaryOperator, Expression, Item, ParameterModeMarker},
    source::SourceMap,
    type_checking::{
        BuiltinType, IntrinsicCallable, NominalKind, ParameterMode, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallTarget, UnitConstructionTarget, UnitExpressionId,
        UnitTypeKind, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};

// The test-only probe matches a static source by exact bytes. Independently
// compare this literal to the existing CLI source generator before lowering.
const SOURCE: &str = r#"
value class Packet(val text: String)
class Bucket(val values: MutableMap<String, Packet>)
class Table(val bucket: Bucket)
fun consumeTable(own table: Table): Unit { println("consumed") }
fun main(): Unit {
    val table = Table(Bucket(mutableMapOf("key" to Packet("left"))))
    val key = "key"
    block {
        borrow val parent = table.bucket.values.requireValue(key)
        borrow val child = parent.text
        println(child)
    }
    consumeTable(table)
}
"#;

fn original() -> String {
    let mut source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/project_cli/map_borrow_return.rs"
    ))
    .split_once("const NESTED_FIELD_CHILD: &str = r#\"")
    .unwrap()
    .1
    .split_once("\"#;")
    .unwrap()
    .0
    .to_owned();
    for (before, after) in [
        (
            "class Bucket(val values: MutableMap<String, String>)",
            "value class Packet(val text: String)\nclass Bucket(val values: MutableMap<String, Packet>)",
        ),
        (
            r#"mutableMapOf("key" to "left")"#,
            r#"mutableMapOf("key" to Packet("left"))"#,
        ),
        (
            "borrow val child = parent",
            "borrow val child = parent.text",
        ),
    ] {
        assert_eq!(source.matches(before).count(), 1);
        source = source.replacen(before, after, 1);
    }
    source
}

#[test]
fn original_nested_map_projected_child_uses_refine_and_retires_source_chain() {
    assert_eq!(original(), SOURCE);
    verify_projected_child(SOURCE, false);
}

#[test]
#[ignore = "BR-X01 exact three-field physical admission pending actual verification"]
fn three_field_projected_child_records_actual_first_gate() {
    let mut source = original();
    for (before, after) in [
        (
            "fun consumeTable(own table: Table)",
            "class Store(val table: Table)\nfun consumeTable(own table: Store)",
        ),
        (
            r#"val table = Table(Bucket(mutableMapOf("key" to Packet("left"))))"#,
            r#"val table = Store(Table(Bucket(mutableMapOf("key" to Packet("left")))))"#,
        ),
        (
            "table.bucket.values.requireValue(key)",
            "table.table.bucket.values.requireValue(key)",
        ),
    ] {
        assert_eq!(source.matches(before).count(), 1);
        source = source.replacen(before, after, 1);
    }
    assert_eq!(source.len(), 511);
    verify_projected_child(&source, true);
}

fn verify_projected_child(source: &str, three: bool) {
    for (layout, root, path) in [
        ("Single-like graph", "single", "map.ko"),
        ("Project-like graph", "src", "Main.ko"),
    ] {
        let mut sources = SourceMap::new();
        let user = sources.add_source(path, source).unwrap();
        let mut descriptors = vec![UnitSourceDescriptor::new(root, path, user)];
        let (mut names, mut types) = standard_environments();
        register_standard(&mut sources, &mut descriptors, &mut names, &mut types);
        let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
        assert!(
            snapshot.names().diagnostics().is_empty(),
            "{layout}: {:?}",
            snapshot.names().diagnostics()
        );
        let names = snapshot.validated_names().unwrap();
        let sources = snapshot.sources();
        assert_eq!(sources.source_text(user), Ok(source));
        let inputs = snapshot.inputs();
        let [user_input] = inputs
            .iter()
            .filter(|input| input.source_id() == user)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual user input")
        };
        let file = user_input.parsed();
        let index = names.names().index();
        let [entry] = index
            .declarations()
            .iter()
            .filter(|d| {
                d.name() == "main"
                    && d.kind() == SymbolKind::Function
                    && d.name_span().source_id() == user
                    && file.roots().contains(&d.root())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual source main")
        };
        let source_unit = entry.source_unit();
        let main_span = file.ast().items().get(entry.root()).unwrap().span();
        let ast = file.ast().expressions();
        let exact = |text| {
            let [id] = ast
                .iter()
                .filter_map(|(id, node)| {
                    let span = node.span();
                    (span.source_id() == main_span.source_id()
                        && span.start() >= main_span.start()
                        && span.end() <= main_span.end()
                        && sources.slice(span) == Ok(text))
                    .then_some(id)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored main expression {text}")
            };
            UnitExpressionId::new(source_unit, id)
        };
        let parent_init = exact(if three {
            "table.table.bucket.values.requireValue(key)"
        } else {
            "table.bucket.values.requireValue(key)"
        });
        let child_init = exact("parent.text");
        let map = exact(if three {
            "table.table.bucket.values"
        } else {
            "table.bucket.values"
        });
        let bucket = exact(if three {
            "table.table.bucket"
        } else {
            "table.bucket"
        });
        let consume = exact("consumeTable(table)");
        let raw = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
        assert!(
            raw.diagnostics().is_empty(),
            "{layout}: {:?}",
            raw.diagnostics()
        );
        complete_compilation_unit_types(sources, &inputs, names, &types, &raw)
            .expect("actual final type admission");
        let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &types, raw)
            .unwrap()
            .into_result()
            .expect("actual basic ownership products");
        assert!(
            owned.diagnostics().is_empty() && owned.deferred().is_empty(),
            "{layout}: diagnostics={:?}, deferred={:?}",
            owned.diagnostics(),
            owned.deferred()
        );
        let t = typed.types();
        // Authenticate the actual preceding construction, not an inferred
        // failed constructor gate. Its typed and ordinary delivery products
        // exist before the later lexical borrow validation starts.
        let pair = exact(r#""key" to Packet("left")"#);
        let packet = exact(r#"Packet("left")"#);
        let map_constructor = exact(r#"mutableMapOf("key" to Packet("left"))"#);
        let bucket_constructor = exact(r#"Bucket(mutableMapOf("key" to Packet("left")))"#);
        let table_constructor = exact(r#"Table(Bucket(mutableMapOf("key" to Packet("left"))))"#);
        let root_constructor = if three {
            exact(r#"Store(Table(Bucket(mutableMapOf("key" to Packet("left")))))"#)
        } else {
            table_constructor
        };
        let Expression::Binary {
            left,
            operator: BinaryOperator::To,
            right,
            ..
        } = ast.get(pair.expression()).unwrap().payload()
        else {
            panic!("actual original Pair expression");
        };
        let key_literal = UnitExpressionId::new(source_unit, *left);
        assert_eq!(sources.slice(ast.get(*left).unwrap().span()), Ok("\"key\""));
        assert_eq!(UnitExpressionId::new(source_unit, *right), packet);
        let map_constructor_fact = t
            .map_construction(map_constructor)
            .expect("actual checked Map construction");
        assert_eq!(map_constructor_fact.expression(), map_constructor);
        assert_eq!(
            map_constructor_fact.callable(),
            IntrinsicCallable::MutableMapOf
        );
        assert_eq!(
            t.expression_type(map_constructor),
            Some(map_constructor_fact.map_type())
        );
        assert_eq!(
            t.expression_type(packet),
            Some(map_constructor_fact.value_type())
        );
        assert_eq!(
            t.expression_type(key_literal),
            Some(map_constructor_fact.key_type())
        );
        let entry_type = map_constructor_fact
            .entry_type()
            .expect("actual Pair entry");
        assert_eq!(t.expression_type(pair), Some(entry_type));
        let standard_pair =
            crate::ssa::unit_lower_test_support::declaration(names, "koven.core", "Pair");
        let pair_source = index
            .declarations()
            .iter()
            .find(|row| row.id() == standard_pair)
            .unwrap()
            .name_span()
            .source_id();
        assert_ne!(pair_source, user);
        assert_eq!(
            sources.source_text(pair_source),
            Ok(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../lang-std/koven/core/pair.ko"
            )))
        );
        assert!(
            matches!(t.types().get(entry_type), Some(UnitTypeKind::Nominal { declaration, arguments })
            if *declaration == standard_pair && arguments.as_slice() == [map_constructor_fact.key_type(), map_constructor_fact.value_type()])
        );
        let Expression::Call { arguments, .. } =
            ast.get(map_constructor.expression()).unwrap().payload()
        else {
            panic!("actual nonempty Map constructor");
        };
        let [entry_argument] = arguments.as_slice() else {
            panic!("one actual Pair operand");
        };
        assert_eq!(
            UnitExpressionId::new(source_unit, entry_argument.value),
            pair
        );
        assert!(entry_argument.named_prefix.is_none() && entry_argument.mode_marker.is_none());

        // Each actual normal construction has its own source-qualified target
        // and ordered completed temporary deliveries. Check both the actual
        // descriptor and its already-produced ownership plan.
        let mut constructors = vec![
            (pair, vec![key_literal, packet]),
            (packet, vec![exact("\"left\"")]),
            (bucket_constructor, vec![map_constructor]),
            (table_constructor, vec![bucket_constructor]),
        ];
        if three {
            constructors.push((root_constructor, vec![table_constructor]));
        }
        for (id, operands) in constructors {
            let description = t.construction(id).expect("actual construction descriptor");
            assert_eq!(description.expression(), id);
            assert_eq!(t.expression_type(id), Some(description.result_type()));
            let UnitConstructionTarget::Nominal(target) = description.target() else {
                panic!("actual nominal constructor");
            };
            if id == pair {
                assert_eq!(target, standard_pair);
            } else {
                assert!(index.declarations().iter().any(|row| row.id() == target
                    && row.source_unit() == source_unit
                    && file.roots().contains(&row.root())));
            }
            assert_eq!(description.arguments().len(), operands.len());
            let [plan] = owned
                .construction_plans()
                .iter()
                .filter(|row| row.construction() == id)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual normal construction plan at {id:?}");
            };
            assert_eq!(plan.target(), description.target());
            assert!(plan.terminating_operand().is_none());
            let obligation = plan
                .root_obligation()
                .expect("actual MoveOnly constructor root");
            assert_eq!(obligation.construction(), id);
            assert_eq!(obligation.result_type(), description.result_type());
            assert_eq!(plan.deliveries().len(), operands.len());
            for (ordinal, ((mapped, delivered), argument)) in description
                .arguments()
                .iter()
                .zip(plan.deliveries())
                .zip(operands)
                .enumerate()
            {
                assert_eq!(
                    (
                        mapped.argument(),
                        mapped.parameter_index(),
                        mapped.evaluation_index(),
                        mapped.mode()
                    ),
                    (argument, ordinal, ordinal, ParameterMode::Value)
                );
                assert_eq!(t.expression_type(argument), Some(mapped.parameter_type()));
                assert_eq!(
                    (
                        delivered.construction(),
                        delivered.argument(),
                        delivered.parameter_index(),
                        delivered.evaluation_index(),
                        delivered.parameter_symbol(),
                        delivered.kind()
                    ),
                    (
                        id,
                        argument,
                        ordinal,
                        ordinal,
                        mapped.parameter_symbol(),
                        ConstructionDeliveryKind::DeliverTemporary
                    )
                );
            }
            println!(
                "br04-pair-frontier {layout} actual constructor={description:?} plan={plan:?}"
            );
        }
        let by_init = |id| {
            let [fact] = owned
                .borrow_results()
                .bindings()
                .iter()
                .filter(|fact| fact.initializer() == id)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual binding {id:?}")
            };
            fact
        };
        let (parent, child) = (by_init(parent_init), by_init(child_init));
        assert_eq!(parent.storage(), BorrowBindingStorage::BorrowedStorage);
        assert_eq!(child.storage(), BorrowBindingStorage::BorrowedStorage);
        assert_eq!(child.parent(), Some(parent.binding()));
        assert_eq!(child.origin(), parent.origin());
        assert!(child.source_loan().is_none());
        let source_loan = parent.source_loan().expect("actual parent Map provider");
        assert_eq!(
            (source_loan.call(), source_loan.argument()),
            (parent_init, map)
        );
        let descriptor = t
            .map_require_value(parent_init)
            .expect("actual Map slot descriptor");
        assert_eq!(descriptor.receiver(), map);
        assert_eq!(
            t.symbol_type(parent.binding()),
            Some(descriptor.value_type())
        );
        let [loan] = owned
            .loans()
            .iter()
            .filter(|row| row.call() == parent_init && row.argument() == map)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual receiver loan")
        };
        assert_eq!(loan.kind(), LoanKind::Shared);
        assert_eq!(loan.target(), parent.origin());
        let UnitLoanTarget::Place(place) = parent.origin() else {
            panic!("actual stable nested field origin")
        };
        let fields = place.as_field_path().expect("actual stable field path");
        assert_eq!(fields.len(), if three { 3 } else { 2 });
        let [bucket_field, map_field] = &fields[fields.len() - 2..] else {
            unreachable!()
        };
        let projection = |expr, kind, field_name: &str| {
            let p = t
                .aggregate_projection(expr)
                .expect("actual typed projection");
            let UnitAggregateProjectionReceiver::Expression(base) = p.receiver() else {
                panic!("actual projection base")
            };
            assert_eq!(p.expression(), expr);
            assert_eq!(p.kind(), UnitAggregateProjectionKind::Field);
            assert_eq!(base.source_unit(), source_unit);
            assert_eq!(t.expression_type(expr), Some(p.ty()));
            let base_ty = t.expression_type(base).unwrap();
            let Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) = t.types().get(base_ty)
            else {
                panic!("actual nominal base")
            };
            let nominal = t
                .signatures()
                .declaration(*declaration)
                .unwrap()
                .nominal()
                .unwrap();
            assert!(arguments.is_empty() && nominal.type_parameters().is_empty());
            assert_eq!(nominal.kind(), kind);
            let [field] = nominal.fields() else {
                panic!("one exact declared field")
            };
            assert_eq!((field.symbol(), field.ty()), (p.field(), p.ty()));
            assert_eq!(sources.slice(field.span()), Ok(field_name));
            (p, base)
        };
        let (mapped, mapped_base) = projection(map, NominalKind::Class, "values");
        assert_eq!(mapped_base, bucket);
        assert_eq!(mapped.field(), *map_field);
        let (outer, base_expr) = projection(bucket, NominalKind::Class, "bucket");
        let root_expr = if three {
            let (extra, root) = projection(base_expr, NominalKind::Class, "table");
            assert_eq!(extra.field(), fields[0]);
            root
        } else {
            base_expr
        };
        assert_eq!(outer.field(), *bucket_field);
        let reference = |id: UnitExpressionId, text| {
            let node = ast.get(id.expression()).unwrap();
            assert!(matches!(node.payload(), Expression::Name));
            assert_eq!(sources.slice(node.span()), Ok(text));
            let [reference] = names.names().references_at(source_unit, node.span()) else {
                panic!("one actual reference")
            };
            let UnitReferenceTarget::Symbol(root) = reference.target() else {
                panic!("actual source symbol")
            };
            *root
        };
        assert_eq!(reference(root_expr, "table"), place.root());
        assert!(owned.formed_owned_locals().contains(&place.root()));
        let (child_projection, child_base) =
            projection(child_init, NominalKind::ValueClass, "text");
        assert_eq!(reference(child_base, "parent"), parent.binding());
        assert_eq!(t.expression_type(child_base), Some(descriptor.value_type()));
        assert_eq!(t.symbol_type(child.binding()), Some(child_projection.ty()));
        assert_eq!(
            t.types().get(child_projection.ty()),
            Some(&UnitTypeKind::Builtin(BuiltinType::String))
        );
        let end = |binding| {
            let [(ordinal, row)] = owned
                .borrow_results()
                .ends()
                .iter()
                .enumerate()
                .filter(|(_, row)| row.binding() == binding)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual end for {binding:?}")
            };
            (ordinal, row.point())
        };
        let (child_order, child_end) = end(child.binding());
        let (parent_order, parent_end) = end(parent.binding());
        assert_eq!(child_end, parent_end);
        assert!(child_order < parent_order);
        let UnitDropPoint::AfterStatement(statement) = child_end else {
            panic!("actual lexical end")
        };
        assert_eq!(statement.source_unit(), source_unit);
        let end_span = file
            .ast()
            .statements()
            .get(statement.statement())
            .unwrap()
            .span();
        assert!(end_span.end() < ast.get(consume.expression()).unwrap().span().start());
        // The lexical ends must precede a real Move of the same authenticated
        // Table root, not merely a call whose source happens to say "table".
        let [consumer] = index
            .declarations()
            .iter()
            .filter(|d| {
                d.name() == "consumeTable"
                    && d.kind() == SymbolKind::Function
                    && d.source_unit() == source_unit
                    && file.roots().contains(&d.root())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored consumer")
        };
        let Item::Function { parameters, .. } =
            file.ast().items().get(consumer.root()).unwrap().payload()
        else {
            panic!("actual consumer function")
        };
        let [parameter] = parameters.as_slice() else {
            panic!("one authored own parameter")
        };
        assert!(matches!(
            parameter.mode_marker,
            Some(ParameterModeMarker::Own(_))
        ));
        let Expression::Call { arguments, .. } = ast.get(consume.expression()).unwrap().payload()
        else {
            panic!("actual consumer call")
        };
        let [argument] = arguments.as_slice() else {
            panic!("one actual consume operand")
        };
        let operand = UnitExpressionId::new(source_unit, argument.value);
        assert_eq!(reference(operand, "table"), place.root());
        let call = t.call(consume).expect("actual checked consumer dispatch");
        assert_eq!(call.target(), UnitCallTarget::Declaration(consumer.id()));
        assert!(call.receiver().is_none());
        let [mapping] = call.arguments() else {
            panic!("one actual consumer mapping")
        };
        let root_ty = t.symbol_type(place.root()).unwrap();
        assert_eq!(t.expression_type(operand), Some(root_ty));
        assert_eq!(
            (
                mapping.argument_index(),
                mapping.parameter_index(),
                mapping.mode(),
                mapping.parameter_type()
            ),
            (0, 0, ParameterMode::Value, root_ty)
        );
        let [delivery] = owned
            .value_deliveries()
            .iter()
            .filter(|row| row.call() == consume && row.argument() == operand)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual owner delivery")
        };
        assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
        assert!(
            delivery
                .place()
                .is_some_and(|moved| moved.is_root() && moved.root() == place.root())
        );
        assert!(owned.call_argument_completed(operand));
        println!(
            "br04-nested-projected {layout} actual consumer={:?} mapped={mapping:?} moved={delivery:?}",
            consumer.id()
        );
        assert_eq!(owned.call_may_dispatch(consume), Some(true));
        println!(
            "br04-nested-projected {layout} source={main_span:?} unit={source_unit:?} root={:?} fields={:?} Map={descriptor:?} parent={parent:?} child={child:?} loan={loan:?} child_end={child_end:?}@{child_order} parent_end={parent_end:?}@{parent_order} end_span={end_span:?}",
            place.root(),
            place.as_field_path()
        );
        let targets = [
            (parent.binding(), parent_init),
            (child.binding(), child_init),
        ];
        let owned = owned.validate().expect("actual validated basic ownership");
        let view =
            owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned).unwrap();
        let ((lowered, completed), rows) =
            n09_scalar_probe::observe_bindings(main_span, source_unit, source, &targets, || {
                observe(|| owned_unit_process_program(&view, entry.id().into()))
            });
        println!("br04-nested-projected {layout} actual visited={rows:?} completed={completed:?}");
        assert!(
            rows.bindings.is_empty(),
            "both exact bindings use their dedicated source proof; no legacy frontier: {rows:?}"
        );
        assert_eq!(rows.entry, [true]);
        assert_eq!(rows.route, ["refine"]);
        let [((signature, body, accepted), visited)] = rows.subset.as_slice() else {
            panic!("one actual subset visit: {rows:?}");
        };
        assert!(*signature && *body && *accepted, "actual subset: {rows:?}");
        assert_eq!(*visited, [Some(true); 4]);

        let (program, plan) = lowered.unwrap_or_else(|error| panic!(
            "{layout}: original nested projected child must lower in ordinary Refine; error={error:?}; span text={:?}",
            error.span().map(|span| sources.slice(span))
        ));
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry_plan(&program, plan).unwrap();
        let id = plan.function();
        let module = program.module(id.module()).unwrap();
        let f = module.function(id).unwrap();
        assert_eq!(f.origin, Origin::Source(main_span));
        let key = (f.name.clone(), main_span.start(), main_span.end());
        let routes = completed
            .iter()
            .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
            .collect::<Vec<_>>();
        assert_eq!(routes, ["refine"]);

        // Start with the exact physical Map slot and follow actual SSA
        // producer identities backwards, not field index alone.
        let instructions = &f.instructions;
        let span = |expr: UnitExpressionId| ast.get(expr.expression()).unwrap().span();
        let [(lookup_at, lookup)] = instructions
            .iter()
            .enumerate()
            .filter(|(_, inst)| matches!(inst.operation, Operation::MapRequireValue { .. }))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact Map slot lookup")
        };
        let Operation::MapRequireValue {
            source: map_loan,
            key,
        } = lookup.operation
        else {
            unreachable!()
        };
        let [EntityId::Loan(parent_loan)] = lookup.results.as_slice() else {
            panic!("actual parent slot loan")
        };
        let belongs_to = |origin: &Origin, expr: UnitExpressionId| {
            let actual = origin.span();
            let expression = span(expr);
            matches!(origin, Origin::Source(_))
                && actual.source_id() == expression.source_id()
                && (actual == expression
                    || (actual.start() <= expression.start() && expression.end() <= actual.end()))
        };
        assert!(belongs_to(&lookup.origin, parent_init));
        let field_base = |loan| {
            let [(ordinal, inst)] = instructions
                .iter()
                .enumerate()
                .filter(|(_, inst)| inst.results.as_slice() == [EntityId::Loan(loan)])
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual physical field loan")
            };
            let Operation::SharedHeapFieldLoan { base, field: 0 } = inst.operation else {
                panic!("one actual declared heap field loan: {inst:?}");
            };
            (ordinal, base)
        };
        let (map_at, bucket_loan) = field_base(map_loan);
        let (bucket_at, table_loan) = field_base(bucket_loan);
        let extra = three.then(|| field_base(table_loan));
        let root_loan = extra.map_or(table_loan, |(_, base)| base);
        let [(table_at, begin)] = instructions
            .iter()
            .enumerate()
            .filter(|(_, inst)| inst.results.as_slice() == [EntityId::Loan(root_loan)])
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual Table root loan")
        };
        let Operation::BorrowBegin {
            place: root_place,
            kind: SsaLoanKind::Shared,
        } = begin.operation
        else {
            panic!("actual Table root Shared loan");
        };
        let [place] = instructions
            .iter()
            .filter(|inst| inst.results.as_slice() == [EntityId::Place(root_place)])
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual root place")
        };
        let Operation::RootPlace { owner } = place.operation else {
            panic!("actual Table root owner")
        };
        let [formation] = instructions
            .iter()
            .filter(|inst| {
                inst.origin == Origin::Source(span(root_constructor))
                    && matches!(inst.operation, Operation::HeapAllocate { .. })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored Table allocation")
        };
        assert_eq!(formation.results.as_slice(), [EntityId::Value(owner)]);

        let [(child_at, child_projection)] = instructions.iter().enumerate().filter(|(_, inst)|
            matches!(inst.operation, Operation::SharedFieldLoan { base, field: 0 } if base == *parent_loan)).collect::<Vec<_>>()[..]
        else { panic!("one exact Packet payload child loan") };
        let [EntityId::Loan(child_loan)] = child_projection.results.as_slice() else {
            panic!("actual String child loan")
        };
        assert_ne!(child_loan, parent_loan);
        assert!(belongs_to(&child_projection.origin, child_init));

        let [(print_at, print)] = instructions.iter().enumerate().filter(|(_, inst)|
            matches!(inst.operation, Operation::PrintString { value } if value == *child_loan)).collect::<Vec<_>>()[..]
        else { panic!("one print of actual retained child") };
        assert!(belongs_to(&print.origin, exact("println(child)")));
        let end = |loan| {
            let [ordinal] = instructions
                .iter()
                .enumerate()
                .filter_map(|(ordinal, inst)| {
                    matches!(inst.operation, Operation::BorrowEnd { loan: ended } if ended == loan)
                        .then_some(ordinal)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual loan retirement {loan:?}")
            };
            ordinal
        };
        let EntityId::Loan(key_loan) = key else {
            panic!("actual lookup key loan");
        };
        let [(consume_at, consumer_call)] = instructions
            .iter()
            .enumerate()
            .filter(|(_, inst)| {
                inst.origin == Origin::Source(span(consume))
                    && matches!(inst.operation, Operation::DirectCall { .. })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one authored owner delivery")
        };
        let Operation::DirectCall {
            callee,
            receiver: None,
            ref arguments,
        } = consumer_call.operation
        else {
            unreachable!()
        };
        let [EntityId::Value(consumed)] = arguments.as_slice() else {
            panic!("actual Table owner operand")
        };
        let same_owner = *consumed == owner || instructions.iter().any(|inst|
            matches!(inst.operation, Operation::RootPlaceTake { owner: original, place } if original == owner && place == root_place)
            && inst.results.as_slice() == [EntityId::Value(*consumed)]);
        assert!(same_owner);
        let actual_callee = program
            .module(callee.module())
            .unwrap()
            .function(callee)
            .unwrap();
        assert_eq!(
            actual_callee.origin,
            Origin::Source(file.ast().items().get(consumer.root()).unwrap().span())
        );
        let mut ordered = vec![table_at];
        if let Some((ordinal, _)) = extra {
            ordered.push(ordinal);
        }
        ordered.extend([
            bucket_at,
            map_at,
            lookup_at,
            end(key_loan),
            child_at,
            print_at,
            end(*child_loan),
            end(*parent_loan),
            end(map_loan),
            end(bucket_loan),
            end(table_loan),
        ]);
        if three {
            ordered.push(end(root_loan));
        }
        ordered.push(consume_at);
        assert!(
            ordered.windows(2).all(|pair| pair[0] < pair[1]),
            "actual physical source chain: {ordered:?}"
        );
        // The original is a straight-line body. Authenticate actual execution
        // order in one real block, not just arena allocation order.
        let event_ids = ordered
            .iter()
            .map(|&ordinal| instructions[ordinal].id)
            .collect::<Vec<_>>();
        let [block] = f
            .blocks
            .iter()
            .filter(|block| event_ids.iter().all(|id| block.instructions.contains(id)))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual block containing the entire normal custody chain")
        };
        assert_eq!(
            block
                .instructions
                .iter()
                .copied()
                .filter(|id| event_ids.contains(id))
                .collect::<Vec<_>>(),
            event_ids
        );
        println!(
            "br04-nested-projected {layout} actual Refine main={id:?}/{main_span:?} source chain {event_ids:?}; SSA/LLVM, not native or host acceptance"
        );
    }
}
