//! Synchronous closure retirement from the actual pending-call state.
use super::*;

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn finish_call_closures(
        &mut self,
        call: UnitExpressionId,
        flows: &mut Flows,
        computed: Option<&super::super::computed_callee::Site>,
    ) {
        let control = self
            .guarded_capture_site
            .filter(|site| site.call == call)
            .map(|site| site.control);
        let mut watch = control.and_then(|control| {
            self.guarded_capture_inputs
                .get(&control)?
                .as_ref()?
                .watch(flow_normal(flows)?, call)
        });
        let mut nested_watch = self.start_nested_choice_retirement(call, flows);
        let mut replace_watch = self.replacement_choice.before_call(call, flows);
        let mut alias_watch = self.start_conditional_alias_retirement(call, flows);
        let mut computed_watch = computed.and_then(|site| site.watch(flow_normal(flows)?));
        for (state, normal) in [
            (&mut flows.next, true),
            (&mut flows.breaks, false),
            (&mut flows.continues, false),
        ] {
            let Some(state) = state else { continue };
            if let Some(origins) = state.pending_closure_calls.remove(&call) {
                for origin in origins {
                    self.release_unheld_closure_with(origin, &BTreeSet::new(), state, |loan| {
                        if normal && let Some(watch) = &mut nested_watch {
                            watch.removed(loan);
                        }
                        if normal && let Some(watch) = &mut replace_watch {
                            watch.removed(loan);
                        }
                        if normal && let Some(watch) = &mut alias_watch {
                            watch.removed(loan);
                        }
                        if normal && let Some(watch) = &mut computed_watch {
                            watch.removed(loan);
                        }
                        if normal && let Some(watch) = &mut watch {
                            watch.removed(loan);
                        }
                    });
                }
            }
        }
        self.finish_nested_choice_retirement(call, nested_watch, flows);
        self.finish_conditional_alias_retirement(call, alias_watch, flows);
        self.replacement_choice
            .after_call(call, replace_watch, flows);
        if let Some(site) = computed {
            let retirement =
                computed_watch.and_then(|watch| site.finish(watch, flow_normal(flows)?));
            self.computed_callee_retirements
                .entry(call)
                .and_modify(|previous| {
                    if previous.as_ref() != retirement.as_ref() {
                        *previous = None;
                    }
                })
                .or_insert(retirement);
        }
        if let Some(control) = control
            && let Some(Some(pair)) = self.guarded_capture_inputs.get_mut(&control)
        {
            pair.retirement = watch.and_then(|watch| pair.finish(watch, flow_normal(flows)?));
        }
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn release_last_closure_use(
        &self,
        expression: ExpressionId,
        flows: &mut Flows,
    ) -> Result<(), OwnershipCheckingError> {
        if let Some(symbol) = self.expression_root_symbol(expression)? {
            if self.expression_live_after[expression.index()].contains(&symbol) {
                return Ok(());
            }
            for state in [&mut flows.next, &mut flows.breaks, &mut flows.continues]
                .into_iter()
                .flatten()
            {
                self.release_closure(symbol, state);
            }
        } else {
            for state in [&mut flows.next, &mut flows.breaks, &mut flows.continues]
                .into_iter()
                .flatten()
            {
                // The completed argument owns its actual result, including a consumed branch-local tail.
                let temporaries = self.closure_origins(expression, state)?;
                for closure in temporaries {
                    self.release_unheld_closure(closure, &BTreeSet::new(), state);
                }
            }
        }
        Ok(())
    }
}

fn flow_normal(flows: &Flows) -> Option<&State> {
    if flows.breaks.is_some() || flows.continues.is_some() {
        return None;
    }
    flows.next.as_ref()
}
