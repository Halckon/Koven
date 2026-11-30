//! The rotating pair is moved into the exact authenticated outer at exhaustion.
use super::*;
impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build::container_for) fn lower_rotating_outer(
        &mut self,
        provider: UnitStatementId,
        body: StatementId,
        at: Span,
    ) -> Result<bool, LoweringError> {
        let Some(plan) = self
            .inputs
            .rotating
            .filter(|plan| plan.site.provider == provider && plan.site.body == body)
        else {
            return Ok(false);
        };
        let missing = || error(LoweringErrorKind::MissingFact, at);
        macro_rules! require {
            ($e:expr) => {
                if !$e {
                    return Err(missing());
                }
            };
        }
        require!(plan.matches(self.inputs));
        let site = plan.site;
        let f = site.f;
        let g = site.g;
        let outer = site.outer;
        let call = site.call;
        let outer_symbol = site.outer_symbol;
        let first_row = self.collect_drops(UnitDropPoint::AfterExpression(site.old_g));
        let [(row, UnitDropTarget::Named(symbol), origin)] = first_row.as_slice() else {
            return Err(missing());
        };
        require!(*symbol == g);
        let carrier::Exits {
            frame,
            source_loan,
            roles,
            join,
        } = self.peel_prior_current(
            carrier::Rotation {
                transfer: carrier::Transfer::Direct,
                provider,
                body,
                f,
                g,
                ga: site.ga,
                fa: site.fa,
                rhs: site.rhs,
                first: Retirement {
                    point: UnitDropPoint::AfterExpression(site.old_g),
                    row: *row,
                    symbol: g,
                    origin: *origin,
                },
                thin: plan.thin,
                captured: plan.captured,
            },
            at,
        )?;

        let rows = self.collect_drops(UnitDropPoint::CallReturn(call));
        use lang_frontend::ownership_checking::UnitClosureCaptureSource;
        require!(matches!(rows.as_slice(),[
           (_, UnitDropTarget::Captured{closure:a,source:UnitClosureCaptureSource::Symbol(second)},_),
           (_, UnitDropTarget::Captured{closure:b,source:UnitClosureCaptureSource::Symbol(first)},_),
           (_, UnitDropTarget::Named(name),_),
        ] if *a==outer && *b==outer && *second==g && *first==f && *name==outer_symbol));
        let outer_span = self.node(outer.expression())?.1;
        let call_span = self.node(call.expression())?.1;
        for (((edge, [prior, current]), variant), field_types) in
            roles.into_iter().zip(&plan.thunks).zip(plan.symbol_types)
        {
            let actual = [current, prior];
            self.bindings.insert(f, actual[0]);
            self.bindings.insert(g, actual[1]);
            self.loops.push(frame);
            let mark = self.enter(edge);
            self.leave_unclaimed(mark, at)?;
            let begin = self.body.blocks[edge.0].statements.len();
            self.drops(UnitDropPoint::LoopExit(provider))?;
            self.loops.pop();
            self.sync_dead();
            require!(!self.dead.contains(&f) && !self.dead.contains(&g) && actual[0] != actual[1]);
            require!(
                actual.map(|slot| self.body.slots[slot.0]) == field_types.map(EntityType::Value)
            );
            let instance = self.value(
                ROp::ClosureConstruct {
                    closure: variant.callable,
                    thunk: variant.thunk,
                    captures: actual.to_vec(),
                },
                EntityType::Value(variant.callable),
                outer_span,
            )?;
            self.dead.extend([f, g]);
            self.bindings.insert(outer_symbol, instance);
            self.dead.remove(&outer_symbol);
            let [end, form] = &self.body.blocks[edge.0].statements[begin..] else {
                return Err(missing());
            };
            require!(matches!(end.op, ROp::BorrowEnd { loan } if loan == source_loan));
            require!(
                form.results == [instance]
                    && matches!(&form.op, ROp::ClosureConstruct { captures, .. } if captures.as_slice() == actual)
            );
            if let Some((idle, _)) = site.idle {
                require!(self.loops.is_empty());
                require!(self.statement(idle.statement())? == Lowered::Unit);
                require!(
                    self.loops.is_empty()
                        && self.bindings.get(&outer_symbol) == Some(&instance)
                        && !self.dead.contains(&outer_symbol)
                );
            }
            let terminal = self.block.ok_or_else(missing)?;
            let terminal_start = self.body.blocks[terminal.0].statements.len();
            self.push(
                ROp::CallableInvoke {
                    callable: instance,
                    arguments: vec![],
                },
                vec![],
                call_span,
            )?;
            self.emit_drops(&rows)?;
            require!(self.dead.contains(&outer_symbol));
            let [invoke, retire] = &self.body.blocks[terminal.0].statements[terminal_start..]
            else {
                return Err(missing());
            };
            require!(
                matches!(&invoke.op,ROp::CallableInvoke{callable,arguments}if *callable==instance && arguments.is_empty())
            );
            require!(matches!(retire.op,ROp::Drop{owner}if owner==instance));
            self.goto(join, at)?;
        }
        self.finish_drops(&rows);
        let sid = |id| UnitStatementId::new(self.inputs.source_unit, id);
        self.nested_borrowed_rebind.pair_idle = site.idle.map(|(statement, _)| statement);
        self.nested_borrowed_rebind.pair_terminal =
            Some((site.scope, [sid(site.outer_stmt), sid(site.terminal)], 0));
        let mark = self.enter(join);
        self.leave_unclaimed(mark, at)?;
        Ok(true)
    }
}
