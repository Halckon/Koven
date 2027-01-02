//! TM-X03: a single sealed, source-qualified caller proof shared by subset and builder.
use super::RefineInputs;
use crate::ssa::borrow_result_support::non_source_inout::{self, NonSourceInoutCallProof};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{ScopeKind, SourceUnitId, SymbolKind, UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        BorrowBindingStorage, LoanKind, OwnershipBindingKind, UnitCallArgumentOwnershipKind,
        UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    },
    parser::{
        AssignmentOperator, Expression, FunctionBody, FunctionForm, Item, NameMarker,
        ParameterModeMarker, ParsedFile, Statement, StringPart, VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode, StringOperationKind,
        UnitCallTarget, UnitCallableTarget, UnitExpressionId, UnitStatementId,
    },
};

impl RefineInputs<'_> {
    pub(in crate::ssa) fn exact_non_source_inout_borrow_call(
        &self,
        call: UnitExpressionId,
    ) -> Option<NonSourceInoutCallProof> {
        let i = self;
        #[cfg(test)]
        let trace = |stage| {
            super::super::route_gate_trace::x03_stage(
                i.span,
                i.parsed
                    .ast()
                    .expressions()
                    .get(call.expression())
                    .ok()
                    .map(|node| node.span()),
                stage,
                true,
            )
        };
        #[cfg(test)]
        trace("caller-proof-start");
        let index = i.drop_index?;
        if call.source_unit() != i.source_unit
            || i.function_item.is_none()
            || i.receiver.is_some()
            || i.function_owner.is_some()
            || i.static_self.is_some()
            || i.borrow_return.is_some()
            || i.carrier_return.is_some()
            || i.constant_owned.is_some()
            || !i.substitutions.is_empty()
            || !i.parameters.is_empty()
            || !i.callables.is_empty()
            || i.return_type != i.typed.types().builtin(BuiltinType::Unit)?
        {
            return None;
        }
        #[cfg(test)]
        trace("caller-entry-facts");
        let crate::ssa::refine::RefineBody::Block(body) = i.body else {
            return None;
        };
        let ast = i.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [
            source_decl,
            aux_decl,
            borrow_decl,
            replace,
            print,
            consume_aux,
            consume_source,
        ] = elements.as_slice()
        else {
            return None;
        };
        #[cfg(test)]
        trace("caller-7-statement-shape");
        let names = i.names.names();
        let parsed_by_source = i.parsed_by_source?;
        let parsed_for = |unit: SourceUnitId| -> Option<&ParsedFile> {
            let indexed = names.index().source_units().get(unit.index())?;
            let parsed = *parsed_by_source.get(unit.index())?;
            let name_unit = names.source_units().get(unit.index())?;
            (indexed.id() == unit
                && indexed.source_id() == parsed.source_id()
                && name_unit.source_unit() == unit)
                .then_some(parsed)
        };
        if !std::ptr::eq(parsed_for(i.source_unit)?, i.parsed) {
            return None;
        }
        let name_unit = names.source_units().get(i.source_unit.index())?;
        let caller = i.source_plan.source(i.source_token)?;
        let UnitCallableTarget::Declaration(caller_decl) = caller.target() else {
            return None;
        };
        if caller.is_specialized() || caller.deinit_owner().is_some() {
            return None;
        }
        let ordinary = |decl: lang_frontend::name_resolution::DeclarationId| {
            let row = names.index().declarations().get(decl.index())?;
            let signature = i.typed.signatures().declaration(decl)?.callable()?;
            let unit = row.source_unit();
            let parsed = parsed_for(unit)?;
            if row.id() != decl
                || row.kind() != SymbolKind::Function
                || signature.target() != UnitCallableTarget::Declaration(decl)
                || signature.name_span() != row.name_span()
                || signature.receiver().is_some()
                || signature.extension_receiver_symbol().is_some()
                || !signature.has_body()
                || !signature.type_parameters().is_empty()
                || signature.return_type() != i.return_type
                || signature.result_source() != CallableResultSource::Owned
            {
                return None;
            }
            let item = parsed.ast().items().get(row.root()).ok()?;
            let Item::Function {
                name: NameMarker::Present(name),
                extension_receiver: None,
                type_parameters,
                parameters,
                form,
                ..
            } = item.payload()
            else {
                return None;
            };
            let block = match form {
                FunctionForm::ImplicitUnitBlock(block)
                | FunctionForm::Explicit {
                    result_source: None,
                    body: FunctionBody::Block(block),
                    ..
                } => *block,
                _ => return None,
            };
            (*name == row.name_span()
                && type_parameters.is_empty()
                && item.span().source_id() == parsed.source_id())
            .then_some((
                unit,
                parsed,
                row.root(),
                parameters.as_slice(),
                signature,
                block,
            ))
        };
        #[cfg(test)]
        trace("source-unit-lookup");
        let (
            caller_unit,
            caller_parsed,
            caller_item,
            caller_parameters,
            caller_signature,
            caller_body,
        ) = ordinary(caller_decl)?;
        if caller_unit != i.source_unit
            || !std::ptr::eq(caller_parsed, i.parsed)
            || Some(caller_item) != i.function_item
            || caller_body != body
            || !caller_parameters.is_empty()
            || !caller_signature.parameters().is_empty()
        {
            return None;
        }
        #[cfg(test)]
        trace("caller-ordinary-identity");
        let descriptor = i.typed.call(call)?;
        let UnitCallTarget::Declaration(decl) = descriptor.target() else {
            return None;
        };
        let signature = i.typed.signatures().declaration(decl)?.callable()?;
        let (actual_decl, string, formal_source, formal_aux) =
            non_source_inout::signature(i.typed, signature)?;
        let declaration = names.index().declarations().get(decl.index())?;
        let provider_unit = declaration.source_unit();
        let provider = parsed_for(provider_unit)?;
        let provider_item = provider.ast().items().get(declaration.root()).ok()?;
        if decl != actual_decl
            || declaration.id() != decl
            || declaration.kind() != SymbolKind::Function
            || declaration.name_span() != signature.name_span()
            || declaration.name_span().source_id() != provider.source_id()
            || provider_item.span().source_id() != provider.source_id()
            || !matches!(provider_item.payload(), Item::Function { name: NameMarker::Present(marker), .. } if *marker == declaration.name_span())
            || formal_source.source_unit() != provider_unit
            || formal_aux.source_unit() != provider_unit
            || descriptor.expression() != call
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || descriptor.return_type() != string
            || descriptor.borrow_return() != signature.borrow_return()
            || !descriptor.instance().type_arguments().is_empty()
            || !i.owned.call_site_was_entered(call)
            || i.owned.call_may_dispatch(call) != Some(true)
        {
            return None;
        }
        #[cfg(test)]
        trace("provider-signature");
        let site = i.source_plan.call_site(i.source_token, call)?;
        let key = site.dispatch_key()?;
        let provider_token = i.source_plan.checked_registered_direct_source(
            caller_decl,
            i.source_token,
            call,
            decl,
        )?;
        if i.source_plan.source(provider_token)? != key
            || key.target() != UnitCallableTarget::Declaration(decl)
            || key.is_specialized()
            || key.deinit_owner().is_some()
            || !site.delegation().is_empty()
            || i.function_ids.get(key)? == i.function_ids.get(caller)?
        {
            return None;
        }
        #[cfg(test)]
        trace("provider-dispatch");
        let node = ast.expressions().get(call.expression()).ok()?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return None;
        };
        let [a, b] = arguments.as_slice() else {
            return None;
        };
        let Some(ParameterModeMarker::Inout(aux_marker)) = b.mode_marker else {
            return None;
        };
        if !type_arguments.is_empty()
            || a.mode_marker.is_some()
            || a.named_prefix.is_some()
            || b.named_prefix.is_some()
            || !matches!(
                ast.expressions().get(*callee).ok()?.payload(),
                Expression::Name
            )
        {
            return None;
        }
        let [callee_ref] =
            names.references_at(i.source_unit, ast.expressions().get(*callee).ok()?.span())
        else {
            return None;
        };
        if callee_ref.target() != &UnitReferenceTarget::Declaration(decl)
            || callee_ref.source_unit() != i.source_unit
        {
            return None;
        }
        #[cfg(test)]
        trace("call-operand-syntax");
        let qualified_root = |parsed: &ParsedFile, unit: SourceUnitId, id: ExpressionId| {
            let node = parsed.ast().expressions().get(id).ok()?;
            let [reference] = names.references_at(unit, node.span()) else {
                return None;
            };
            let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
                return None;
            };
            (matches!(node.payload(), Expression::Name)
                && node.span().source_id() == parsed.source_id()
                && reference.source_unit() == unit
                && symbol.source_unit() == unit)
                .then_some(*symbol)
        };
        let root = |id| qualified_root(i.parsed, i.source_unit, id);
        let (source_root, aux_root) = (root(a.value)?, root(b.value)?);
        if source_root == aux_root {
            return None;
        }
        #[cfg(test)]
        trace("distinct-caller-roots");
        let local = |stmt: StatementId, symbol: UnitSymbolId| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(stmt).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind,
                name: NameMarker::Present(marker),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let row = name_unit
                .resolution()
                .symbols()
                .get(symbol.symbol().index())?;
            let scope = name_unit.resolution().scopes().get(row.scope().index())?;
            (row.id() == symbol.symbol()
                && symbol.source_unit() == i.source_unit
                && row.kind() == SymbolKind::Variable
                && scope.kind() == ScopeKind::Block
                && scope.span() == Some(ast.statements().get(body).ok()?.span())
                && row.span() == *marker
                && !row.is_synthetic()
                && i.typed.symbol_type(symbol) == Some(string))
            .then_some((*kind, *initializer))
        };
        let at = |id| UnitExpressionId::new(i.source_unit, id);
        let literal_clone = |expression: ExpressionId| {
            let id = at(expression);
            let Expression::Call {
                callee,
                arguments,
                type_arguments,
                ..
            } = ast.expressions().get(expression).ok()?.payload()
            else {
                return None;
            };
            let Expression::Member {
                receiver,
                safe: false,
                ..
            } = ast.expressions().get(*callee).ok()?.payload()
            else {
                return None;
            };
            // The ordinary subset's StringClone gate independently validates
            // its ownership effect. Do not rescan the Unit effect table here.
            let descriptor = index.non_source_inout_string_operation(i.typed, id)?;
            (arguments.is_empty()
                && type_arguments.is_empty()
                && matches!(ast.expressions().get(*receiver).ok()?.payload(),
                    Expression::String { parts } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
                && descriptor.expression() == id
                && descriptor.receiver() == at(*receiver)
                && descriptor.kind() == StringOperationKind::Clone
                && !descriptor.is_safe()
                && descriptor.receiver_mode() == ParameterMode::Borrow
                && descriptor.result_mode() == ParameterMode::Value
                && descriptor.receiver_type() == string
                && descriptor.result_type() == string
                && i.typed.expression_type(at(*receiver)) == Some(string)
                && i.typed.expression_type(id) == Some(string)
                && i.typed.expression_category(id) == Some(ExpressionCategory::Temporary))
                .then_some(())
        };
        for (statement, symbol, kind) in [
            (*source_decl, source_root, VariableKind::Val),
            (*aux_decl, aux_root, VariableKind::Var),
        ] {
            let (actual_kind, initializer) = local(statement, symbol)?;
            if actual_kind != kind
                || literal_clone(initializer).is_none()
                || i.owned
                    .formed_owned_locals()
                    .binary_search(&symbol)
                    .is_err()
                // Ordinary val/var roots are recorded in formed_owned_locals,
                // not the parameter/iteration binding descriptor table.
                || i.owned.binding_kind(symbol).is_some()
            {
                return None;
            }
        }
        #[cfg(test)]
        trace("owned-literal-clone-births");
        let (source_arg, aux_arg) = (at(a.value), at(b.value));
        let [first, second] = descriptor.arguments() else {
            return None;
        };
        let contracts = i.owned.call_argument_contracts();
        let [first_contract, second_contract] = index.argument_contract_rows(call, contracts)
        else {
            return None;
        };
        let loans = i.owned.loans();
        let [formal_source, formal_aux] = signature.parameters() else {
            return None;
        };
        let (source_fact, aux_fact) = (
            index.exact_call_loan(call, source_arg, loans)?,
            index.exact_call_loan(call, aux_arg, loans)?,
        );
        for (
            ordinal,
            operand,
            mapping,
            contract,
            formal,
            loan,
            mode,
            kind,
            loan_kind,
            symbol,
            begin,
        ) in [
            (
                0,
                source_arg,
                first,
                contracts.get(*first_contract)?,
                formal_source,
                source_fact,
                ParameterMode::Borrow,
                UnitCallArgumentOwnershipKind::SharedLoan,
                LoanKind::Shared,
                source_root,
                ast.expressions().get(a.value).ok()?.span(),
            ),
            (
                1,
                aux_arg,
                second,
                contracts.get(*second_contract)?,
                formal_aux,
                aux_fact,
                ParameterMode::Inout,
                UnitCallArgumentOwnershipKind::ExclusiveLoan,
                LoanKind::Exclusive,
                aux_root,
                aux_marker,
            ),
        ] {
            let span = ast.expressions().get(operand.expression()).ok()?.span();
            if mapping.argument_index() != ordinal
                || mapping.parameter_index() != ordinal
                || mapping.mode() != mode
                || mapping.category() != ExpressionCategory::Place
                || mapping.parameter_type() != string
                || mapping.crosses_thread()
                || !i.owned.call_argument_completed(operand)
                || i.typed.expression_type(operand) != Some(string)
                || i.typed.expression_category(operand) != Some(ExpressionCategory::Place)
                || contract.call() != call
                || contract.argument() != operand
                || contract.parameter_index() != ordinal
                || contract.kind() != kind
                || contract.parameter_type() != string
                || contract.crosses_thread()
                || contract.category() != ExpressionCategory::Place
                || contract.call_span() != node.span()
                || contract.argument_span() != span
                || contract.loan_begin_span() != begin
                || contract.parameter_span() != Some(formal.span())
                || loan.call() != call
                || loan.argument() != operand
                || loan.kind() != loan_kind
                || loan.begin_span() != begin
                || loan.end_span() != node.span()
                || loan.parameter_span() != Some(formal.span())
                || !matches!(loan.target(),UnitLoanTarget::Place(place) if place.is_root() && place.root()==symbol)
            {
                return None;
            }
        }
        #[cfg(test)]
        trace("exact-argument-contracts-loans");
        let return_point = UnitDropPoint::CallReturn(call);
        // The auxiliary's current String is dead after this call: the next
        // statement replaces it. The validated local declaration identifies
        // its original owner, and the builder takes the value back after
        // ending the short Exclusive loan before consuming this exact drop.
        let aux_origin = name_unit
            .resolution()
            .symbols()
            .get(aux_root.symbol().index())?
            .span();
        let drops = i.owned.drops();
        let auxiliary_retirement = matches!(
            index.emission_rows(return_point, drops),
            [row] if drops.get(*row).is_some_and(|fact|
                fact.point() == return_point
                    && fact.target() == UnitDropTarget::Named(aux_root)
                    && fact.value_origin() == aux_origin
                    && !fact.is_conditional_temporary())
        ) && !i
            .owned
            .conditional_owners()
            .is_some_and(|facts| facts.drops_at(return_point, aux_root));
        if !auxiliary_retirement
            || index
                .first_conditional_emission(return_point, i.owned.conditional_receiver_drops())
                .is_some()
            || !index
                .binding_end_rows(return_point, i.owned.borrow_results().ends())
                .is_empty()
            || index.call_loan_count(call, loans) != 2
            || index.direct_call_end_count(call, i.owned.direct_call_loan_ends()) != 0
            || !index
                .value_delivery_rows(call, i.owned.value_deliveries())
                .is_empty()
        {
            // Observe the actual indexed lowering facts only on rejection,
            // keeping the ordinary admission and its short-circuit order intact.
            #[cfg(test)]
            if super::super::route_gate_trace::x03_enabled(i.span) {
                for (stage, accepted) in [
                    (
                        "call-return-exact-auxiliary-retirement",
                        auxiliary_retirement,
                    ),
                    (
                        "call-return-no-conditional-drops",
                        index
                            .first_conditional_emission(
                                return_point,
                                i.owned.conditional_receiver_drops(),
                            )
                            .is_none(),
                    ),
                    (
                        "call-return-no-binding-ends",
                        index
                            .binding_end_rows(return_point, i.owned.borrow_results().ends())
                            .is_empty(),
                    ),
                    (
                        "call-return-exact-two-loans",
                        index.call_loan_count(call, loans) == 2,
                    ),
                    (
                        "call-return-no-direct-ends",
                        index.direct_call_end_count(call, i.owned.direct_call_loan_ends()) == 0,
                    ),
                    (
                        "call-return-no-value-deliveries",
                        index
                            .value_delivery_rows(call, i.owned.value_deliveries())
                            .is_empty(),
                    ),
                ] {
                    super::super::route_gate_trace::x03_stage(
                        i.span,
                        Some(node.span()),
                        stage,
                        accepted,
                    );
                }
            }
            return None;
        }
        #[cfg(test)]
        trace("call-return-exclusions");
        let handoff = index.non_source_inout_handoff(call, i.owned.borrow_call_handoffs())?;
        if handoff.source_loan() != source_fact
            || handoff.auxiliary_loan_ends() != std::slice::from_ref(aux_fact)
            || handoff.point() != UnitDropPoint::CallReturn(call)
        {
            return None;
        }
        #[cfg(test)]
        trace("auxiliary-handoff");
        let binding = handoff.binding();
        let fact =
            index.binding_initializer(i.owned.borrow_results().bindings(), call, Some(binding))?;
        let source_loan = fact.source_loan()?;
        let (kind, initializer) = local(*borrow_decl, binding)?;
        if kind != VariableKind::BorrowVal(fact.marker_span())
            || at(initializer) != call
            || binding == source_root
            || binding == aux_root
            || fact.binding() != binding
            || fact.initializer() != call
            || fact.storage() != BorrowBindingStorage::BorrowedStorage
            || fact.origin() != source_fact.target()
            || fact.parent().is_some()
            || source_loan.call() != call
            || source_loan.argument() != source_arg
        {
            return None;
        }
        #[cfg(test)]
        trace("borrow-binding");
        let statement_expr = |stmt: StatementId| {
            let Statement::Expression { expression } = ast.statements().get(stmt).ok()?.payload()
            else {
                return None;
            };
            Some(*expression)
        };
        let Expression::Assignment {
            target,
            operator: AssignmentOperator::Assign,
            value,
            ..
        } = ast
            .expressions()
            .get(statement_expr(*replace)?)
            .ok()?
            .payload()
        else {
            return None;
        };
        if root(*target) != Some(aux_root) || literal_clone(*value).is_none() {
            return None;
        }
        // Exact tail: print the still-live result, then move the changed auxiliary
        // and the original source. Neither other loan nor result can escape.
        #[cfg(test)]
        trace("auxiliary-replacement");
        let mut consume_target = None;
        for (stmt, expected, mode) in [
            (*print, binding, ParameterMode::Borrow),
            (*consume_aux, aux_root, ParameterMode::Value),
            (*consume_source, source_root, ParameterMode::Value),
        ] {
            let expression = statement_expr(stmt)?;
            let Expression::Call {
                callee,
                arguments,
                type_arguments,
                ..
            } = ast.expressions().get(expression).ok()?.payload()
            else {
                return None;
            };
            let [operand] = arguments.as_slice() else {
                return None;
            };
            let d = i.typed.call(at(expression))?;
            let [m] = d.arguments() else { return None };
            if root(operand.value) != Some(expected)
                || !type_arguments.is_empty()
                || operand.mode_marker.is_some()
                || operand.named_prefix.is_some()
                || d.expression() != at(expression)
                || !d.instance().type_arguments().is_empty()
                || !i.owned.call_site_was_entered(at(expression))
                || i.owned.call_may_dispatch(at(expression)) != Some(true)
                || d.receiver().is_some()
                || d.aborts()
                || d.result_source() != CallableResultSource::Owned
                || d.return_type() != i.return_type
                || m.argument_index() != 0
                || m.parameter_index() != 0
                || m.crosses_thread()
                || m.mode() != mode
                || m.parameter_type() != string
                || (mode == ParameterMode::Borrow
                    && (!d.prints_line()
                        || !matches!(
                            ast.expressions().get(*callee).ok()?.payload(),
                            Expression::Name
                        )))
                || (mode == ParameterMode::Value
                    && !matches!(d.target(), UnitCallTarget::Declaration(_)))
            {
                return None;
            }
            if mode == ParameterMode::Value {
                let UnitCallTarget::Declaration(target) = d.target() else {
                    return None;
                };
                let callee_node = ast.expressions().get(*callee).ok()?;
                let [reference] = names.references_at(i.source_unit, callee_node.span()) else {
                    return None;
                };
                let dispatch = i.source_plan.call_site(i.source_token, at(expression))?;
                let key = dispatch.dispatch_key()?;
                let fid = *i.function_ids.get(key)?;
                let target_token = i.source_plan.checked_registered_direct_source(
                    caller_decl,
                    i.source_token,
                    at(expression),
                    target,
                )?;
                if i.source_plan.source(target_token)? != key
                    || !matches!(callee_node.payload(), Expression::Name)
                    || reference.source_unit() != i.source_unit
                    || reference.target() != &UnitReferenceTarget::Declaration(target)
                    || key.target() != UnitCallableTarget::Declaration(target)
                    || key.is_specialized()
                    || key.deinit_owner().is_some()
                    || !dispatch.delegation().is_empty()
                    || fid == *i.function_ids.get(caller)?
                    || consume_target.is_some_and(|previous| previous != (target, fid))
                {
                    return None;
                }
                consume_target = Some((target, fid));
                let (unit, parsed, _, syntax, sig, consume_body) = ordinary(target)?;
                if unit != provider_unit {
                    return None;
                }
                let consume_ast = parsed.ast();
                let consume_names = names.source_units().get(unit.index())?;
                let [formal] = sig.parameters() else {
                    return None;
                };
                let [parameter] = syntax else { return None };
                let formal_root = formal.symbol()?;
                let NameMarker::Present(marker) = parameter.name else {
                    return None;
                };
                let row = consume_names
                    .resolution()
                    .symbols()
                    .get(formal_root.symbol().index())?;
                if formal.mode() != ParameterMode::Value
                    || formal.ty() != string
                    || !matches!(parameter.mode_marker, Some(ParameterModeMarker::Own(_)))
                    || formal_root.source_unit() != unit
                    || row.id() != formal_root.symbol()
                    || row.kind() != SymbolKind::ValueParameter
                    || row.span() != marker
                    || row.is_synthetic()
                    || i.typed.symbol_type(formal_root) != Some(string)
                    || i.owned.binding_kind(formal_root) != Some(OwnershipBindingKind::Owned)
                {
                    return None;
                }
                let Statement::Block { elements } =
                    consume_ast.statements().get(consume_body).ok()?.payload()
                else {
                    return None;
                };
                let [print_stmt] = elements.as_slice() else {
                    return None;
                };
                let Statement::Expression {
                    expression: print_id,
                } = consume_ast.statements().get(*print_stmt).ok()?.payload()
                else {
                    return None;
                };
                let print_id = *print_id;
                let print_key = UnitExpressionId::new(unit, print_id);
                let Expression::Call {
                    callee,
                    arguments,
                    type_arguments,
                    ..
                } = consume_ast.expressions().get(print_id).ok()?.payload()
                else {
                    return None;
                };
                let [arg] = arguments.as_slice() else {
                    return None;
                };
                let print = i.typed.call(print_key)?;
                let [mapping] = print.arguments() else {
                    return None;
                };
                if !matches!(
                    consume_ast.expressions().get(*callee).ok()?.payload(),
                    Expression::Name
                ) || !type_arguments.is_empty()
                    || arg.mode_marker.is_some()
                    || arg.named_prefix.is_some()
                    || qualified_root(parsed, unit, arg.value) != Some(formal_root)
                    || print.expression() != print_key
                    || !print.prints_line()
                    || print.aborts()
                    || print.receiver().is_some()
                    || print.result_source() != CallableResultSource::Owned
                    || print.return_type() != i.return_type
                    || !print.instance().type_arguments().is_empty()
                    || mapping.argument_index() != 0
                    || mapping.parameter_index() != 0
                    || mapping.mode() != ParameterMode::Borrow
                    || mapping.parameter_type() != string
                    || mapping.crosses_thread()
                {
                    return None;
                }
            }
        }
        #[cfg(test)]
        trace("exact-tail-consumers");
        let point = UnitDropPoint::AfterStatement(UnitStatementId::new(i.source_unit, *print));
        let ends = i.owned.borrow_results().ends();
        let [end] = index.binding_end_rows(point, ends) else {
            return None;
        };
        if ends.get(*end)?.binding() != binding {
            return None;
        }
        #[cfg(test)]
        trace("binding-end");
        Some(NonSourceInoutCallProof {
            source_arg,
            aux_arg,
            source_root,
            aux_root,
            source_loan,
            binding,
        })
    }
}
