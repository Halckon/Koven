//! Exact #1015 ordinary conditional-owner acceptance. Private historical probes
//! are intentionally unchanged. Poll is a selected compilation root only: the
//! source's empty main cannot prove that body, and poll must never be executed.
use super::{observe, register_standard};
use crate::ssa::{
    model::{EntityId, Function, Instruction, Module, Operation, Origin, Program},
    unit_lower::orchestrate::lower_unit_from_facts,
    verify::verify_program,
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        OwnershipDeferredReason, UnitConditionalOwnerEdge as Edge,
        UnitConditionalOwnerState as Custody, UnitDropPoint, UnitDropTarget,
        check_compilation_unit_conditional_ownership, owned_compilation_unit_view,
    },
    parser::{Expression, FunctionBody, FunctionForm, Item, Statement},
    source::{SourceMap, Span},
    type_checking::{
        UnitExpressionId, UnitStatementId, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};
mod paths;

const DYNAMIC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../bench/v1-repairs/additional/dynamic.ko"
));
const NO_OUTER: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../bench/v1-repairs/additional/no-outer.ko"
));
const VISIBLE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../bench/v1-repairs/additional/drop-dynamic.ko"
));
const DIRECT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../bench/v1-repairs/book-probes/direct/reduced.ko"
));
const ALTERNATIVE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../bench/v1-repairs/book-probes/alternative/reduced.ko"
));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Dynamic,
    NoOuter,
    Visible,
    Direct,
    Alternative,
}
impl Case {
    fn poll(self) -> bool {
        matches!(self, Self::Direct | Self::Alternative)
    }
    fn actor(self) -> &'static str {
        if self.poll() {
            "poll"
        } else if self == Self::NoOuter {
            "main"
        } else {
            "work"
        }
    }
    fn raw(self) -> &'static str {
        match self {
            Self::Dynamic => DYNAMIC,
            Self::NoOuter => NO_OUTER,
            Self::Visible => VISIBLE,
            Self::Direct => DIRECT,
            Self::Alternative => ALTERNATIVE,
        }
    }
}

#[test]
#[ignore = "P0-04 exact original ordinary conditional owner source and physical CFG"]
fn p004_original_ordinary_conditional_owner_paths() {
    assert_eq!((DYNAMIC.len(), NO_OUTER.len()), (147, 101));
    for case in [Case::Dynamic, Case::NoOuter] {
        for rooted in [false, true] {
            inspect(case, rooted);
        }
    }
}

#[test]
#[ignore = "P0-04 separate pre-existing visible destructor control, same-object native"]
fn p004_visible_drop_control_same_object() {
    for rooted in [false, true] {
        inspect(Case::Visible, rooted);
    }
}

#[test]
#[ignore = "P0-03 exact ordinary selected poll body compile only, never native poll"]
fn p003_original_poll_ordinary_conditional_owner_paths() {
    assert_eq!((DIRECT.len(), ALTERNATIVE.len()), (638, 674));
    for case in [Case::Direct, Case::Alternative] {
        for rooted in [false, true] {
            inspect(case, rooted);
        }
    }
}

fn one<T>(rows: impl Iterator<Item = T>, label: &str) -> T {
    let mut rows = rows;
    let first = rows.next().unwrap_or_else(|| panic!("missing {label}"));
    assert!(rows.next().is_none(), "duplicate {label}");
    first
}
fn inside(outer: Span, inner: Span) -> bool {
    outer.source_id() == inner.source_id()
        && outer.start() <= inner.start()
        && inner.end() <= outer.end()
}
fn source_function(program: &Program, span: Span) -> &Function {
    one(
        program
            .modules
            .iter()
            .flat_map(|module| &module.functions)
            .filter(|f| f.origin == Origin::Source(span)),
        "actual source actor",
    )
}
fn route(routes: &super::Counts, actor: &Function) {
    let origin = actor.origin.span();
    let key = (actor.name.clone(), origin.start(), origin.end());
    let actual = routes
        .iter()
        .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
        .collect::<Vec<_>>();
    println!(
        "actual ordinary actor {:?} {origin:?} routes={actual:?}",
        actor.id()
    );
    assert_eq!(
        actual,
        ["refine"],
        "actual source-matched actor must select Refine"
    );
}
fn inspect(case: Case, rooted: bool) {
    let raw = case.raw();
    let text = if rooted {
        format!("package app\n{raw}")
    } else {
        raw.to_owned()
    };
    let path = if rooted { "app/Main.ko" } else { "main.ko" };
    let root_path = if rooted { "src" } else { "single" };
    let mut sources = SourceMap::new();
    let source = sources.add_source(path, &text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root_path, path, source)];
    let (mut names, mut env) = standard_environments();
    if case.poll() {
        register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
    }
    let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
    let sources = snapshot.sources();
    let names = snapshot.validated_names().expect("ordinary names");
    let inputs = snapshot.inputs();
    let input = one(
        inputs.iter().filter(|row| row.source_id() == source),
        "authored source",
    );
    assert_eq!(sources.source_text(source), Ok(text.as_str()));
    assert_eq!(input.root_identity(), Some(root_path));
    assert_eq!(input.logical_path(), Some(path));
    let parsed = input.parsed();
    let ast = parsed.ast();
    let raw_types = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
    assert!(raw_types.diagnostics().is_empty());
    complete_compilation_unit_types(sources, &inputs, names, &env, &raw_types).unwrap();
    let (types, ordinary) = analyze_basic_unit_ownership(sources, &inputs, names, &env, raw_types)
        .unwrap()
        .into_result()
        .expect("actual ordinary analysis");
    assert!(ordinary.diagnostics().is_empty());
    let decl = |name| {
        one(
            names.names().index().declarations().iter().filter(|row| {
                row.kind() == SymbolKind::Function
                    && row.name_span().source_id() == source
                    && row.name() == name
            }),
            "authored declaration",
        )
    };
    let worker = decl(case.actor());
    let main = decl("main");
    let unit = worker.source_unit();
    let scope = ast.items().get(worker.root()).unwrap().span();
    let main_span = ast.items().get(main.root()).unwrap().span();
    let roster = &names.names().source_units()[unit.index()];
    let local = |name| {
        let symbol = one(
            roster.resolution().symbols().iter().filter(|symbol| {
                symbol.kind() == SymbolKind::Variable
                    && inside(scope, symbol.span())
                    && sources.slice(symbol.span()) == Ok(name)
            }),
            "actual local binding",
        );
        (UnitSymbolId::new(unit, symbol.id()), symbol.span())
    };
    let (root, root_span) = local(if case.poll() { "connection" } else { "item" });
    let (child, child_span) = local(if case.poll() { "stream" } else { "x" });
    let expression = |spelling| {
        one(
            ast.expressions().iter().filter_map(|(id, node)| {
                (inside(scope, node.span()) && sources.slice(node.span()) == Ok(spelling))
                    .then_some((UnitExpressionId::new(unit, id), node.span()))
            }),
            "actual expression",
        )
    };
    let (control, branch_statement, body_point, condition_span) = if case.poll() {
        let (control, subject) = one(
            ast.expressions()
                .iter()
                .filter_map(|(id, node)| match node.payload() {
                    Expression::When {
                        subject: Some(subject),
                        ..
                    } if inside(scope, node.span()) => Some((id, *subject)),
                    _ => None,
                }),
            "actual terminal when",
        );
        let [reference] = names
            .names()
            .references_at(unit, ast.expressions().get(subject).unwrap().span())
        else {
            panic!("one actual Result subject reference")
        };
        assert!(matches!(reference.target(),UnitReferenceTarget::Symbol(symbol) if *symbol==root));
        let body = one(
            ast.statements()
                .iter()
                .filter_map(|(_, node)| match node.payload() {
                    Statement::While { body, .. } if inside(scope, node.span()) => Some(*body),
                    _ => None,
                }),
            "actual poll round body",
        );
        (
            UnitExpressionId::new(unit, control),
            None,
            UnitDropPoint::AfterStatement(UnitStatementId::new(unit, body)),
            None,
        )
    } else {
        let (control, condition, then) = one(
            ast.expressions()
                .iter()
                .filter_map(|(id, node)| match node.payload() {
                    Expression::If {
                        condition,
                        then_branch,
                        else_branch: None,
                        ..
                    } if inside(scope, node.span()) => Some((id, *condition, *then_branch)),
                    _ => None,
                }),
            "actual no-else If",
        );
        let Item::Function { form, .. } = ast.items().get(worker.root()).unwrap().payload() else {
            panic!("actual worker")
        };
        let body = match form {
            FunctionForm::ImplicitUnitBlock(body)
            | FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            } => *body,
            _ => panic!("actual block body"),
        };
        (
            UnitExpressionId::new(unit, control),
            Some(UnitStatementId::new(unit, then)),
            UnitDropPoint::AfterStatement(UnitStatementId::new(unit, body)),
            Some(ast.expressions().get(condition).unwrap().span()),
        )
    };
    println!(
        "P0 {case:?} rooted={rooted} actor={scope:?} ordinary deferred={:?}",
        ordinary.deferred()
    );
    let owned = if ordinary.deferred().is_empty() {
        // The named Err control and a constant branch may already be ordinary.
        assert!(matches!(case, Case::Alternative | Case::NoOuter));
        ordinary.validate().expect("ordinary accepted product")
    } else {
        let [marker] = ordinary.deferred() else {
            panic!("one exact original ordinary deferral")
        };
        assert_eq!(marker.expression(), control);
        assert_eq!(marker.reason(), OwnershipDeferredReason::ResourceLifetime);
        check_compilation_unit_conditional_ownership(
            sources, &inputs, names, &env, &types, &ordinary,
        )
        .unwrap()
        .expect("actual ordinary ADR-0053 fallback accepts, not private evidence")
    };
    let product = owned.ownership();
    assert!(product.diagnostics().is_empty() && product.deferred().is_empty());
    let conditional = product.conditional_owners();
    let conditional_root = conditional.symbols().contains(&root);
    if matches!(case, Case::Dynamic | Case::Visible | Case::Direct) {
        assert!(
            conditional_root,
            "exact root needs actual conditional owner"
        )
    }
    if conditional_root {
        assert_eq!(
            conditional
                .symbols()
                .iter()
                .filter(|symbol| symbol.source_unit() == unit)
                .copied()
                .collect::<Vec<_>>(),
            [root]
        );
        for (branch, custody) in [(0, Custody::Moved), (1, Custody::Held)] {
            assert_eq!(
                conditional.edge(Edge::Branch { control, branch }),
                &[(root, custody)]
            );
        }
        let drop = one(
            product
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(root)),
            "actual root cleanup fact",
        );
        assert_eq!(drop.value_origin(), root_span);
        assert_eq!(drop.point(), body_point);
        assert!(conditional.drops_at(drop.point(), root));
    } else {
        assert!(matches!(case, Case::NoOuter | Case::Alternative));
    }
    if let Some(then) = branch_statement {
        let drop = one(
            product
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(child)),
            "actual moved child cleanup fact",
        );
        assert_eq!(drop.value_origin(), child_span);
        assert_eq!(drop.point(), UnitDropPoint::AfterStatement(then));
        assert!(!conditional.drops_at(drop.point(), child));
    }
    let view = owned_compilation_unit_view(sources, &inputs, names, &env, &types, &owned)
        .expect("actual ordinary owned Unit view");
    if case.poll() {
        let (lowered, routes) = observe(|| {
            lower_unit_from_facts(
                sources,
                &inputs,
                names,
                types.types(),
                view.ownership(),
                None,
                worker.id(),
            )
        });
        let (program, entry) = lowered.unwrap_or_else(|e| {
            panic!("actual selected poll gate refused: {e:?}; routes={routes:?}")
        });
        verify_program(&program).expect("selected poll actual SSA");
        crate::llvm::render_verified_program(&program)
            .expect("selected poll actual LLVM, never native run");
        let module = program.module(entry.module()).unwrap();
        let f = source_function(&program, scope);
        assert_eq!(f.id(), entry, "select actual poll rather than empty main");
        route(&routes, f);
        let (accept, accept_span) = expression("listener.accept(1.milliseconds)");
        let (append, append_span) = expression("peers.add(stream)");
        let (success, success_span) = expression("connection.success");
        let (err, err_span) = expression("connection.error");
        let (timeout, timeout_span) = expression(if case == Case::Direct {
            "timeout(connection.error)"
        } else {
            "timeout(reason)"
        });
        let (abort, abort_span) = expression("exitProcess(3)");
        let (_, or_left) = expression("peers.size == 0");
        // Exact checked source and actual ordinary delivery, never infer a loan
        // from spelling or an old private observation.
        for id in [accept, append, timeout, abort] {
            assert!(types.types().call(id).is_some());
        }
        let target_span = |id, expected_name, expected_path| {
            let call = types.types().call(id).unwrap();
            let span = match call.target() {
                lang_frontend::type_checking::UnitCallTarget::Declaration(id) => {
                    names.names().index().declarations()[id.index()].name_span()
                }
                lang_frontend::type_checking::UnitCallTarget::Symbol(symbol) => {
                    names.names().source_units()[symbol.source_unit().index()]
                        .resolution()
                        .symbols()
                        .get(symbol.symbol().index())
                        .unwrap()
                        .span()
                }
                other => panic!("actual canonical call declaration {other:?}"),
            };
            assert_eq!(sources.slice(span), Ok(expected_name));
            let input = one(
                inputs
                    .iter()
                    .filter(|row| row.source_id() == span.source_id()),
                "actual canonical target source",
            );
            assert_eq!(input.root_identity(), Some("koven-std"));
            assert_eq!(input.logical_path(), Some(expected_path));
            span
        };
        let accept_target = target_span(accept, "accept", "koven/net/net.ko");
        let abort_target = target_span(abort, "exitProcess", "koven/system/system.ko");
        assert!(
            types.types().aggregate_projection(success).is_some()
                && types.types().aggregate_projection(err).is_some()
        );
        let delivery=one(product.value_deliveries().iter().filter(|row|row.call()==append && matches!(row.source(),lang_frontend::ownership_checking::UnitValueDeliverySource::Place(place) if place.root()==child && place.is_root())),"actual moved child delivery");
        assert_eq!(
            delivery.kind(),
            lang_frontend::ownership_checking::UnitValueDeliveryKind::Move
        );
        let timeout_loan = one(
            product.loans().iter().filter(|row| {
                row.call() == timeout
                    && row.kind() == lang_frontend::ownership_checking::LoanKind::Shared
            }),
            "actual timeout Shared loan",
        );
        assert!(
            matches!(timeout_loan.target(),lang_frontend::ownership_checking::UnitLoanTarget::Place(place) if place.root()==if case==Case::Direct{root}else{local("reason").0})
        );
        let exact_argument = if case == Case::Direct {
            err
        } else {
            expression("reason").0
        };
        assert_eq!(timeout_loan.argument(), exact_argument);
        assert!(
            product.call_site_was_entered(timeout)
                && product.call_argument_completed(exact_argument)
        );
        let timeout_decl = decl("timeout");
        assert_eq!(
            types.types().call(timeout).unwrap().target(),
            lang_frontend::type_checking::UnitCallTarget::Declaration(timeout_decl.id())
        );
        let timeout_fn = source_function(
            &program,
            ast.items().get(timeout_decl.root()).unwrap().span(),
        );
        paths::poll(
            module,
            f,
            paths::PollSpans {
                accept: accept_span,
                accept_target,
                append: append_span,
                success: success_span,
                error: err_span,
                timeout: timeout_span,
                abort: abort_span,
                abort_target,
                or_left,
                root: root_span,
            },
            timeout_fn.id(),
            conditional_root,
        );
        println!(
            "P003 selected actual poll strict physical compiler-only proof; no network execution"
        );
    } else {
        let (lowered, routes) =
            observe(|| crate::native::owned_unit_process_program(&view, main.id().into()));
        let (program, plan) = lowered.unwrap_or_else(|e| {
            panic!("ordinary P004 process program refused: {e:?}; routes={routes:?}")
        });
        verify_program(&program).expect("actual ordinary P004 SSA");
        crate::llvm::render_verified_program_with_entry_plan(&program, plan)
            .expect("actual ordinary P004 LLVM");
        let f = source_function(&program, scope);
        let main_fn = source_function(&program, main_span);
        assert_eq!(main_fn.id(), plan.function());
        route(&routes, f);
        route(&routes, main_fn);
        if case != Case::NoOuter {
            let calls=main_fn.instructions.iter().filter(|row|matches!(row.operation,Operation::DirectCall{callee,..} if callee==f.id())).collect::<Vec<_>>();
            assert_eq!(calls.len(), if case == Case::Visible { 2 } else { 1 });
            for (row, spelling) in calls.iter().zip(["work(false)", "work(true)"]) {
                assert_eq!(sources.slice(row.origin.span()), Ok(spelling));
            }
        }
        let (_, formation) = expression("Item()");
        let deinit_span = one(
            ast.items().iter().filter_map(|(_, node)| {
                matches!(node.payload(), Item::Deinit { .. }).then_some(node.span())
            }),
            "actual Item deinit",
        );
        let module = program.module(f.id().module()).unwrap();
        paths::lexical(
            module,
            f,
            formation,
            root_span,
            child_span,
            condition_span.unwrap(),
            deinit_span,
            case != Case::NoOuter,
            conditional_root,
        );
        if case == Case::Visible {
            visible_native(&program, plan, sources);
        }
    }
}

fn visible_native(
    program: &Program,
    plan: crate::llvm::entry::NativeEntryPlan,
    sources: &SourceMap,
) {
    use crate::{
        native_tests::TestDirectory,
        test_support::{self, diagnostics},
    };
    use std::{process::Command, time::Duration};
    let dir = TestDirectory::create();
    let object = dir.join("p004.o");
    let exe = dir.join("p004");
    crate::llvm::emit_verified_object(program, sources, plan, &object)
        .expect("same visible-control object");
    test_support::assert_native_object(&std::fs::read(&object).unwrap());
    let mut link = Command::new(test_support::clang());
    link.arg(&object)
        .arg("-o")
        .arg(&exe)
        .current_dir(dir.join("."));
    if cfg!(target_os = "linux") {
        link.arg("-lm");
    }
    let linked =
        test_support::output_within(&mut link, Duration::from_secs(30), "visible P004 link");
    diagnostics::assert_diagnostic!(linked.status.success(), "link failed {linked:?}");
    let output = test_support::output_within(
        Command::new(&exe).current_dir(dir.join(".")),
        Duration::from_secs(30),
        "visible P004 child",
    );
    diagnostics::assert_diagnostic!(
        output.status.code() == Some(0)
            && output.stdout == b"keep\ndrop\nmove\ndrop\ndone\n"
            && output.stderr.is_empty(),
        "separate visible destructor control {output:?}"
    );
}
