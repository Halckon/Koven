//! A one-call cfg(test) receipt to observe the actual previously rejected candidate.
//! It is not production admission: it has no ABI, no verifier exemption and no
//! public API. It cannot be activated without a sealed ordinary source plan.
use super::*;
use crate::ssa::{
    model::{
        CaptureSlot, ClosureCaptureMode as SsaMode, ClosureCaptureOperand, EntityId, FunctionId,
        LoanId, LoanKind as SsaLoanKind, Operation, Origin, Program, ScalarConstant, SsaTypeKind,
        ValueId,
    },
    refine::{RefineCallable, RefineCapture, RefineInputs},
    verify::{VerifyErrorKind, VerifyErrors, VerifyLocation},
};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug)]
struct WriterSlots {
    thunk: FunctionId,
    root: usize,
    initial: usize,
    held: usize,
    owner: usize,
}
#[derive(Clone, Copy, Debug)]
struct WrapperSlots {
    thunk: FunctionId,
    owner: usize,
    writer_binding: usize,
    view: usize,
    parent: usize,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Physical {
    pub(super) host: FunctionId,
    pub(super) writer_thunk: FunctionId,
    pub(super) wrapper_thunk: FunctionId,
    pub(super) root: LoanId,
    pub(super) initial: ValueId,
    pub(super) held: LoanId,
    pub(super) writer: ValueId,
    pub(super) wrapper: ValueId,
    pub(super) view: LoanId,
    pub(super) parent: LoanId,
}

#[derive(Debug, Default)]
struct Report {
    permits: usize,
    formed: usize,
    physical: Option<Physical>,
    final_calls: usize,
    actual_old_denial: bool,
    verification_errors: usize,
}

struct Probe {
    // Pointer values are used for equality only, not dereferenced. The original
    // objects remain alive for the synchronous test invocation; RAII clears TLS.
    sources: *const lang_frontend::source::SourceMap,
    names: *const ValidatedCompilationUnitNames,
    typed: *const CompilationUnitTypes,
    owned: *const (),
    plan: SourcePlan,
    host_item: ItemId,
    host: Option<FunctionId>,
    writer: Option<WriterSlots>,
    wrapper_binding: Option<usize>,
    wrapper: Option<WrapperSlots>,
    report: Report,
}
thread_local! {static PROBE:RefCell<Option<Probe>>=const{RefCell::new(None)};}

pub(in crate::ssa) fn active() -> bool {
    PROBE.with(|p| p.borrow().is_some())
}

fn data_ptr(facts: &dyn UnitLoweringFacts) -> *const () {
    std::ptr::from_ref(facts).cast::<()>()
}

impl Probe {
    fn exact_host(&self, inputs: &RefineInputs<'_>) -> Option<FunctionId> {
        if !std::ptr::eq(self.sources, inputs.sources)
            || !std::ptr::eq(self.names, inputs.names)
            || !std::ptr::eq(self.typed, inputs.typed)
            || self.owned != data_ptr(inputs.owned)
            || inputs.source_unit != self.plan.source_unit
            || inputs.function_item != Some(self.host_item)
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        if key.target() != UnitCallableTarget::Declaration(self.plan.lexical) {
            return None;
        }
        inputs.function_ids.get(key).copied()
    }
}

fn observe<T>(index: &Index<'_, '_>, plan: SourcePlan, lower: impl FnOnce() -> T) -> (T, Report) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            PROBE.with(|p| {
                p.borrow_mut().take();
            });
        }
    }
    let view = &index.view;
    let host_item = view.names().names().index().declarations()[plan.lexical.index()].root();
    PROBE.with(|p| {
        assert!(p.borrow().is_none());
        *p.borrow_mut() = Some(Probe {
            sources: std::ptr::from_ref(view.sources()),
            names: std::ptr::from_ref(view.names()),
            typed: std::ptr::from_ref(view.types()),
            owned: data_ptr(view.ownership()),
            plan,
            host_item,
            host: None,
            writer: None,
            wrapper_binding: None,
            wrapper: None,
            report: Report::default(),
        });
    });
    let _reset = Reset;
    let result = lower();
    let report = PROBE.with(|p| p.borrow_mut().take().unwrap().report);
    (result, report)
}

/// Permit only the one exact source-plan wrapper during this private test. The
/// actual origin slot is independently mapped at emission. No normal frontend
/// or verifier fact is synthesized or changed.
pub(in crate::ssa) fn permit(
    inputs: &RefineInputs<'_>,
    lambda: UnitExpressionId,
    span: Span,
    capture: &RefineCapture,
    wrapper: &RefineCallable,
    source_slot: usize,
    types: &[SsaTypeKind],
) -> bool {
    PROBE.with(|p| {
        let mut state = p.borrow_mut();
        let Some(p) = state.as_mut() else {
            return false;
        };
        let Some(host) = p.exact_host(inputs) else {
            return false;
        };
        let Some(writer) = p.writer else {
            return false;
        };
        let Some(writer_plan) = inputs.callables.get(&p.plan.writer) else {
            return false;
        };
        if p.host != Some(host)
            || lambda != p.plan.wrapper
            || span != p.plan.wrapper_span
            || wrapper.captures.len() != 1
            || capture.symbol != p.plan.writer_symbol
            || capture.mode != ClosureCaptureMode::Shared
            || capture.effect != ClosureCaptureEffect::Borrow
            || capture.borrow_kind != Some(LoanKind::Shared)
            || capture.captured_view.is_none()
            || capture.ty != writer_plan.callable
            || writer_plan.thunk != writer.thunk
            || p.wrapper_binding.is_some()
        {
            return false;
        }
        let Some(SsaTypeKind::ConcreteClosure {
            signature,
            captures,
            ..
        }) = types.get(capture.ty.index())
        else {
            return false;
        };
        let [root] = captures.as_slice() else {
            return false;
        };
        if !signature.parameters.is_empty()
            || !signature.returns.is_empty()
            || signature.never_returns
            || root.mode != SsaMode::Exclusive
            || types.get(root.ty.index())
                != Some(&SsaTypeKind::Integer {
                    bits: 32,
                    signed: true,
                })
        {
            return false;
        }
        p.wrapper_binding = Some(source_slot);
        p.report.permits += 1;
        true
    })
}

#[allow(clippy::too_many_arguments)]
pub(in crate::ssa) fn formed(
    inputs: &RefineInputs<'_>,
    lambda: UnitExpressionId,
    callable: &RefineCallable,
    result: usize,
    root: Option<usize>,
    initial: Option<usize>,
    captures: &[usize],
    parents: &[usize],
) {
    PROBE.with(|p| {
        let mut probe = p.borrow_mut();
        let Some(p) = probe.as_mut() else {
            return;
        };
        let Some(host) = p.exact_host(inputs) else {
            return;
        };
        if lambda == p.plan.writer {
            let [capture] = callable.captures.as_slice() else {
                panic!("exact writer capture");
            };
            let [held] = captures else {
                panic!("real single held slot");
            };
            assert_eq!(capture.symbol, p.plan.root);
            assert_eq!(capture.borrow_kind, Some(LoanKind::Exclusive));
            assert!(parents.is_empty());
            assert!(p.host.replace(host).is_none());
            assert!(
                p.writer
                    .replace(WriterSlots {
                        thunk: callable.thunk,
                        root: root.expect("actual root slot"),
                        initial: initial.expect("actual single root initialization"),
                        held: *held,
                        owner: result
                    })
                    .is_none()
            );
            p.report.formed += 1;
        } else if lambda == p.plan.wrapper {
            assert_eq!(p.host, Some(host));
            let [view] = captures else {
                panic!("real single wrapper view");
            };
            let [parent] = parents else {
                panic!("real single parent loan");
            };
            assert!(
                p.wrapper
                    .replace(WrapperSlots {
                        thunk: callable.thunk,
                        owner: result,
                        writer_binding: p.wrapper_binding.expect("exact prepared writer binding"),
                        view: *view,
                        parent: *parent
                    })
                    .is_none()
            );
            p.report.formed += 1;
        }
    });
}

pub(in crate::ssa) fn emitted(function: FunctionId, lookup: impl Fn(usize) -> Option<EntityId>) {
    PROBE.with(|p| {
        let mut probe = p.borrow_mut();
        let Some(p) = probe.as_mut() else {
            return;
        };
        if p.host != Some(function) {
            return;
        }
        let writer = p.writer.expect("writer plan emitted");
        let wrapper = p.wrapper.expect("wrapper plan emitted");
        let value = |slot| match lookup(slot) {
            Some(EntityId::Value(v)) => v,
            other => panic!("actual ValueId for Slot {slot}: {other:?}"),
        };
        let loan = |slot| match lookup(slot) {
            Some(EntityId::Loan(l)) => l,
            other => panic!("actual LoanId for Slot {slot}: {other:?}"),
        };
        let w = value(writer.owner);
        assert_eq!(
            value(wrapper.writer_binding),
            w,
            "actual alias maps to the source-issued writer ValueId"
        );
        assert!(
            p.report
                .physical
                .replace(Physical {
                    host: function,
                    writer_thunk: writer.thunk,
                    wrapper_thunk: wrapper.thunk,
                    root: loan(writer.root),
                    initial: value(writer.initial),
                    held: loan(writer.held),
                    writer: w,
                    wrapper: value(wrapper.owner),
                    view: loan(wrapper.view),
                    parent: loan(wrapper.parent)
                })
                .is_none()
        );
    });
}

/// Check the exact emitted identities against the original source receipt.
/// The complete original verifier result is retained, never replaced.
pub(in crate::ssa) fn final_artifact(program: &Program, verification: &Result<(), VerifyErrors>) {
    PROBE.with(|state|{
        let mut state=state.borrow_mut();
        let Some(p)=state.as_mut() else {return;};
        eprintln!("private actual rejected wrapper: plan={:?} report={:?} verification={verification:?}\nmodel={:#?}",p.plan,p.report,program.modules);
        let ids=p.report.physical.expect("actual host slot mapping");
        let module=program.module(ids.host.module()).unwrap();
        let host=module.function(ids.host).unwrap();
        let writer=module.function(ids.writer_thunk).unwrap();
        let wrapper=module.function(ids.wrapper_thunk).unwrap();
        assert_eq!(writer.origin,Origin::Source(p.plan.writer_span));
        assert_eq!(wrapper.origin,Origin::Source(p.plan.wrapper_span));
        assert_ne!(ids.writer_thunk,ids.wrapper_thunk);
        let find=|entity:EntityId| {
            let crate::ssa::model::Definition::InstructionResult{instruction,..}=host.entity(entity).unwrap().definition else {panic!("actual definition");};
            host.instruction(instruction).unwrap()
        };
        let init=find(EntityId::Value(ids.initial));
        assert_eq!(init.origin,Origin::Source(p.plan.root_initializer_span));
        assert_eq!(init.operation,Operation::Constant(ScalarConstant::Integer(p.plan.root_initializer_literal)));
        let open=find(EntityId::Loan(ids.root));
        assert_eq!(open.operation,Operation::CaptureSlot(CaptureSlot::Open{value:ids.initial}));
        let held=find(EntityId::Loan(ids.held));
        assert_eq!(held.operation,Operation::ExclusiveRootReborrow{source:ids.root});
        let formed=find(EntityId::Value(ids.writer));
        assert_eq!(formed.origin,Origin::Source(p.plan.writer_span));
        assert!(matches!(&formed.operation,Operation::ClosureConstruct{thunk,captures,..}
            if *thunk==ids.writer_thunk && captures.as_slice()==[ClosureCaptureOperand::Exclusive(ids.held)]));
        let view=find(EntityId::Loan(ids.view));
        assert_eq!(view.operation,Operation::CallableViewOf{source:ids.parent});
        let parent=find(EntityId::Loan(ids.parent));
        let Operation::BorrowBegin{place,kind:SsaLoanKind::Shared}=parent.operation else {panic!("actual writer shared parent");};
        assert_eq!(find(EntityId::Place(place)).operation,Operation::RootPlace{owner:ids.writer});
        let formed_wrapper=find(EntityId::Value(ids.wrapper));
        assert_eq!(formed_wrapper.origin,Origin::Source(p.plan.wrapper_span));
        assert!(matches!(&formed_wrapper.operation,Operation::ClosureConstruct{thunk,captures,..}
            if *thunk==ids.wrapper_thunk && captures.as_slice()==[ClosureCaptureOperand::Shared(ids.view)]));
        let ingress=host.instructions.iter().filter(|row|row.origin==Origin::Source(p.plan.ingress_span)
            && matches!(&row.operation,Operation::CallableInvoke{callable,arguments} if *callable==ids.wrapper && arguments.is_empty())).count();
        assert_eq!(ingress,1);
        super::physical_certificate::check_real_candidate_and_mutations(module, &p.plan, ids);
        let errors=verification.as_ref().expect_err("normal independent verifier remains closed");
        p.report.final_calls+=1;
        p.report.verification_errors=errors.errors.len();
        assert_eq!(errors.errors.len(), 1, "exact original old denial only");
        p.report.actual_old_denial=errors.errors.iter().any(|error|
            matches!(error.kind,VerifyErrorKind::OperationContract{reason:"a closure with exclusive captures cannot be captured"})
            && error.location==VerifyLocation::Instruction(formed_wrapper.id));
    });
}

#[test]
fn sealed_private_wrapper_observes_actual_emission_without_verifier_permission() {
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        ownership_checking::owned_compilation_unit_view,
        source::SourceMap,
        type_checking::{complete_compilation_unit_types, standard_environments},
    };
    for rooted in [false, true] {
        for text in [
            "fun main(): Unit { var n = 0; val w = { n = 1 }; val x = { w() }; x() }",
            r#"fun main(): Unit { var n = 0; val w = { n += 1; println("${n}") }; val x = { w(); w() }; x() }"#,
            "fun main() { var number = 7; val write = { number = 11 }; val run = { write(); write() }; run() }",
            r#"fun main() { var number = 7; val write = { number += 3; println("${number}") }; val run = { write() }; run() }"#,
        ] {
            let mut sources = SourceMap::new();
            let (source, file) = parsed(&mut sources, "wrapper-emission.ko", text);
            let inputs = [if rooted {
                SourceUnitInput::new("root", "wrapper-emission.ko", source, &file)
            } else {
                SourceUnitInput::memory_document(source, &file)
            }];
            let (env, types) = standard_environments();
            let (names, typed, owned) = analyze(&sources, &inputs, &env, &types);
            let final_types =
                complete_compilation_unit_types(&sources, &inputs, &names, &types, typed.types())
                    .unwrap()
                    .to_owned_receipt();
            let view =
                owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned)
                    .unwrap()
                    .with_final_types(&final_types)
                    .unwrap();
            let index = Index::new(view).unwrap();
            let entry = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|decl| decl.name() == "main")
                .unwrap()
                .id();
            let plan = nominate(&index, entry).expect("actual same-analysis narrow source plan");
            let default = crate::ssa::unit_lower::lower_owned_unit_with_entry(&index.view, entry);
            assert!(
                matches!(&default, Err(error) if error.kind == LoweringErrorKind::UnsupportedNode),
                "ordinary default admission remains closed: {:?}",
                default.as_ref().err()
            );
            let (result, report) = observe(&index, plan, || {
                crate::ssa::unit_lower::lower_owned_unit_with_entry(&index.view, entry)
            });
            assert!(
                matches!(&result, Err(error) if error.kind == LoweringErrorKind::InvalidModel),
                "private observation cannot produce an accepted program: {:?}; {report:?}",
                result.as_ref().err()
            );
            assert_eq!(
                report.permits, 1,
                "exact private formation reached, {report:?}"
            );
            assert_eq!(
                report.formed, 2,
                "real writer and wrapper formation, {report:?}"
            );
            assert!(
                report.physical.is_some(),
                "real source slot mapping, {report:?}"
            );
            assert_eq!(
                report.final_calls, 1,
                "original final verifier reached once, {report:?}"
            );
            assert!(
                report.actual_old_denial,
                "old final verifier refusal at actual wrapper, {report:?}"
            );
            assert!(report.verification_errors > 0);
        }
    }
}
