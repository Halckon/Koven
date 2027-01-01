//! R08: two ordinary calls to an existing conditional generic String worker.
//! Admission only: all operands, local formations and cleanup are already
//! checked, and the ordinary builder retains its existing ABI and operations.
use super::*;
use crate::ssa::model::FunctionId;
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        OwnershipBindingKind, UnitConditionalOwnerEdge, UnitConditionalOwnerState,
        UnitValueDeliveryKind, UnitValueDeliverySource,
    },
    parser::{NameMarker, ParameterModeMarker, VariableKind},
    type_checking::{
        Copyability, UnitExpressionId, UnitItemId, UnitTypeId, UnitTypeKind,
        UnitTypeParameterBound, UnitTypeRefId,
    },
};

struct Pair {
    target: DeclarationId,
    worker: FunctionId,
    root: UnitSymbolId,
    delivered: [UnitExpressionId; 2],
    producer: UnitExpressionId,
    observer: UnitExpressionId,
    drop: usize,
}

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn r08_string_conditional_driver(&self) -> Option<()> {
        let (scope, body) = self.ordinary_unit_driver()?;
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        let ast = inputs.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [local_a, output_a, local_b, output_b] = elements.as_slice() else {
            return None;
        };
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
        if inputs.typed.copyability(string) != Copyability::MoveOnly
            || inputs.typed.copyability(boolean) != Copyability::Copyable
        {
            return None;
        }
        let a = self.r08_pair(*local_a, *output_a, true, string, boolean)?;
        let b = self.r08_pair(*local_b, *output_b, false, string, boolean)?;
        let all_delivered = [
            a.delivered[0],
            a.delivered[1],
            b.delivered[0],
            b.delivered[1],
        ];
        let calls = [a.producer, a.observer, b.producer, b.observer];
        if a.target != b.target
            || a.worker != b.worker
            || a.root == b.root
            || a.drop == b.drop
            || !distinct(&all_delivered)
            || !distinct(&calls)
        {
            return None;
        }
        let drops = inputs.owned.drops();
        let conditional = inputs.owned.conditional_receiver_drops();
        let mut rows = index.candidates(inputs.names, inputs.source_unit, scope, drops)?;
        rows.sort_unstable();
        let mut wanted = [a.drop, b.drop];
        wanted.sort_unstable();
        if rows != wanted
            || !index
                .conditional_candidates(inputs.names, inputs.source_unit, scope, conditional)?
                .is_empty()
        {
            return None;
        }
        let mut points = vec![UnitDropPoint::FunctionEntry(UnitItemId::new(
            inputs.source_unit,
            inputs.function_item?,
        ))];
        self.driver_statement_points(body, &mut points)?;
        if wanted
            .iter()
            .any(|&row| !points.contains(&drops[row].point()))
            || calls
                .iter()
                .any(|&call| !points.contains(&UnitDropPoint::CallReturn(call)))
        {
            return None;
        }
        let ends = inputs.owned.direct_call_loan_ends();
        points
            .into_iter()
            .all(|point| {
                let expected = wanted
                    .iter()
                    .copied()
                    .filter(|&row| drops[row].point() == point)
                    .collect::<Vec<_>>();
                driver_point_matches(
                    index.emission_rows(point, drops),
                    &expected,
                    index
                        .first_conditional_emission(point, conditional)
                        .is_some(),
                    index.direct_call_end_rows(point, ends).len(),
                    usize::from(
                        calls
                            .iter()
                            .any(|&call| point == UnitDropPoint::CallReturn(call)),
                    ),
                    !index
                        .binding_end_rows(point, inputs.owned.borrow_results().ends())
                        .is_empty(),
                )
            })
            .then_some(())
    }

    fn r08_pair(
        &self,
        local: StatementId,
        observer: StatementId,
        flag_value: bool,
        string: UnitTypeId,
        boolean: UnitTypeId,
    ) -> Option<Pair> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let index = inputs.drop_index?;
        let Statement::LocalVariable { declaration } = ast.statements().get(local).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(marker),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let expression = *initializer;
        let node = ast.expressions().get(expression).ok()?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return None;
        };
        let ([flag, left, right], [type_ref]) = (arguments.as_slice(), type_arguments.as_slice())
        else {
            return None;
        };
        if inputs.typed.type_ref_type(UnitTypeRefId::new(inputs.source_unit, *type_ref)) != Some(string)
            || !matches!(ast.expressions().get(flag.value).ok()?.payload(), Expression::Literal(LiteralKind::Boolean(v)) if *v == flag_value)
            || !matches!(ast.expressions().get(*callee).ok()?.payload(), Expression::Name)
            || ![left, right].iter().all(|arg| matches!(ast.expressions().get(arg.value).ok().map(|n| n.payload()), Some(Expression::String { parts }) if parts.iter().all(|p| matches!(p, StringPart::Text(_)))))
        {
            return None;
        }
        let call = self.id(expression);
        let descriptor = inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        let [reference] = self.references_at(ast.expressions().get(*callee).ok()?.span()) else {
            return None;
        };
        if reference.source_unit() != inputs.source_unit
            || reference.target() != &UnitReferenceTarget::Declaration(target)
        {
            return None;
        }
        let formals = self.r08_worker(target, string, boolean)?;
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let dispatch = site.dispatch_key()?;
        let worker = *inputs.function_ids.get(dispatch)?;
        if inputs
            .function_ids
            .get(inputs.source_plan.source(inputs.source_token)?)
            == Some(&worker)
            || dispatch.target() != UnitCallableTarget::Declaration(target)
            || dispatch.type_arguments() != [string]
            || dispatch.static_self().is_some()
            || dispatch.deinit_owner().is_some()
            || !dispatch.callable_arguments().is_empty()
            || !site.delegation().is_empty()
            || descriptor.expression() != call
            || descriptor.instance().type_arguments() != [string]
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || descriptor.result_source() != CallableResultSource::Owned
            || descriptor.return_type() != string
            || self.expression_type(expression) != Some(string)
            || inputs.typed.expression_category(call) != Some(ExpressionCategory::Temporary)
            || inputs.typed.expression_falls_through(call) != Some(true)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
        {
            return None;
        }
        let [f, l, r] = descriptor.arguments() else {
            return None;
        };
        let contracts = inputs.owned.call_argument_contracts();
        let [c0, c1, c2] = index.argument_contract_rows(call, contracts) else {
            return None;
        };
        for (ordinal, (argument, mapping, row, ty, mode, kind)) in [
            (
                flag,
                f,
                *c0,
                boolean,
                ParameterMode::Borrow,
                UnitCallArgumentOwnershipKind::SharedLoan,
            ),
            (
                left,
                l,
                *c1,
                string,
                ParameterMode::Value,
                UnitCallArgumentOwnershipKind::Value,
            ),
            (
                right,
                r,
                *c2,
                string,
                ParameterMode::Value,
                UnitCallArgumentOwnershipKind::Value,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let id = self.id(argument.value);
            let span = ast.expressions().get(argument.value).ok()?.span();
            let contract = contracts.get(row)?;
            if argument.mode_marker.is_some()
                || argument.named_prefix.is_some()
                || self.expression_type(argument.value) != Some(ty)
                || inputs.typed.expression_falls_through(id) != Some(true)
                || inputs.typed.expression_category(id) != Some(ExpressionCategory::Temporary)
                || !inputs.owned.call_argument_completed(id)
                || mapping.argument_index() != ordinal
                || mapping.parameter_index() != ordinal
                || mapping.mode() != mode
                || mapping.parameter_type() != ty
                || mapping.category() != ExpressionCategory::Temporary
                || mapping.crosses_thread()
                || contract.call() != call
                || contract.argument() != id
                || contract.parameter_index() != ordinal
                || contract.parameter_type() != ty
                || contract.kind() != kind
                || contract.category() != ExpressionCategory::Temporary
                || contract.crosses_thread()
                || contract.argument_span() != span
                || contract.call_span() != node.span()
                || contract.parameter_span() != Some(formals[ordinal])
                || contract.loan_begin_span() != span
            {
                return None;
            }
        }
        let flag_id = self.id(flag.value);
        let delivered = [self.id(left.value), self.id(right.value)];
        let deliveries = inputs.owned.value_deliveries();
        let [d0, d1] = index.value_delivery_rows(call, deliveries) else {
            return None;
        };
        for (i, row) in [*d0, *d1].into_iter().enumerate() {
            let delivery = deliveries.get(row)?;
            if delivery.call() != call
                || delivery.argument() != delivered[i]
                || delivery.kind() != UnitValueDeliveryKind::Temporary
                || delivery.source() != &UnitValueDeliverySource::Temporary(delivered[i])
                || delivery.span() != ast.expressions().get([left, right][i].value).ok()?.span()
                || delivery.parameter_span() != Some(formals[i + 1])
            {
                return None;
            }
        }
        if !distinct(&[flag_id, delivered[0], delivered[1]]) {
            return None;
        }
        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(call, flag_id, loans)?;
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let [end] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let end = ends.get(*end)?;
        if index.call_loan_count(call, loans) != 1
            || index.direct_call_end_count(call, ends) != 1
            || loan.kind() != LoanKind::Shared
            || loan.target() != &UnitLoanTarget::Temporary(flag_id)
            || loan.begin_span() != ast.expressions().get(flag.value).ok()?.span()
            || loan.end_span() != node.span()
            || loan.parameter_span() != Some(formals[0])
            || end.loan() != loan
            || end.point() != point
            || end.preceding_drops() != 0
            || end.preceding_call_loan_ends() != 0
        {
            return None;
        }

        let (root, print_arg) = self.closed_string_print_receipt(observer, *marker, string)?;
        let Statement::Expression {
            expression: print_expression,
        } = ast.statements().get(observer).ok()?.payload()
        else {
            return None;
        };
        let print = self.id(*print_expression);
        let print_node = ast.expressions().get(*print_expression).ok()?;
        let Expression::Call {
            callee, arguments, ..
        } = print_node.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let argument_span = ast.expressions().get(argument.value).ok()?.span();
        if self.id(argument.value) != print_arg
            || !matches!(
                ast.expressions().get(*callee).ok()?.payload(),
                Expression::Name
            )
        {
            return None;
        }
        let print_descriptor = inputs.typed.call(print)?;
        let print_point = UnitDropPoint::CallReturn(print);
        let drops = inputs.owned.drops();
        let [drop] = index.emission_rows(print_point, drops) else {
            return None;
        };
        let [print_contract] = index.argument_contract_rows(print, contracts) else {
            return None;
        };
        let contract = contracts.get(*print_contract)?;
        if print_descriptor.expression() != print
            || !print_descriptor.instance().type_arguments().is_empty()
            || contract.call() != print
            || contract.argument() != print_arg
            || contract.parameter_index() != 0
            || contract.parameter_type() != string
            || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
            || contract.category() != ExpressionCategory::Place
            || contract.crosses_thread()
            || contract.parameter_span().is_some()
            || contract.call_span() != print_node.span()
            || contract.argument_span() != argument_span
            || contract.loan_begin_span() != argument_span
            || !index.value_delivery_rows(print, deliveries).is_empty()
        {
            return None;
        }
        Some(Pair {
            target,
            worker,
            root,
            delivered,
            producer: call,
            observer: print,
            drop: *drop,
        })
    }

    // Only the already supported expression-bodied generic worker; an explicit
    // block return or different same-signature declaration cannot qualify.
    fn r08_worker(
        &self,
        target: DeclarationId,
        string: UnitTypeId,
        boolean: UnitTypeId,
    ) -> Option<[Span; 3]> {
        let inputs = self.inputs;
        let names = inputs.names.names();
        let decl = names.index().declarations().get(target.index())?;
        let source = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        if decl.id() != target
            || decl.kind() != SymbolKind::Function
            || decl.source_unit() != inputs.source_unit
            || source.id() != inputs.source_unit
            || source.source_id() != inputs.parsed.source_id()
            || decl.name_span().source_id() != source.source_id()
        {
            return None;
        }
        let signature = inputs.typed.signatures().declaration(target)?.callable()?;
        let [parameter] = signature.type_parameters() else {
            return None;
        };
        let [f, a, b] = signature.parameters() else {
            return None;
        };
        let generic = a.ty();
        if signature.target() != UnitCallableTarget::Declaration(target)
            || !signature.has_body()
            || signature.name_span() != decl.name_span()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || signature.result_source() != CallableResultSource::Owned
            || signature.return_type() != generic
            || b.ty() != generic
            || inputs.typed.types().get(generic) != Some(&UnitTypeKind::TypeParameter(*parameter))
            || parameter.source_unit() != inputs.source_unit
            || inputs
                .typed
                .signatures()
                .type_parameter(*parameter)?
                .bound()
                != UnitTypeParameterBound::Any
            || f.ty() != boolean
            || f.mode() != ParameterMode::Borrow
            || a.mode() != ParameterMode::Value
            || b.mode() != ParameterMode::Value
            || inputs.typed.copyability(string) != Copyability::MoveOnly
        {
            return None;
        }
        let (item, syntax, scope) =
            crate::ssa::unit_lower::unwrap_modified(inputs.parsed, decl.root()).ok()?;
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    body:
                        FunctionBody::Expression {
                            expression: control,
                            ..
                        },
                    ..
                },
            ..
        } = syntax
        else {
            return None;
        };
        if source_function_item(
            inputs.parsed,
            decl.root(),
            decl.name_span(),
            item,
            &RefineBody::Expression(control),
        )? || !matches!(type_parameters.as_slice(), [p] if p.bound.is_none())
        {
            return None;
        }
        let [sf, sa, sb] = parameters.as_slice() else {
            return None;
        };
        let roots = [f.symbol()?, a.symbol()?, b.symbol()?];
        if !distinct(&roots) {
            return None;
        }
        let name_unit = names.source_units().get(inputs.source_unit.index())?;
        for (formal, syntax, root, mode, kind) in [
            (
                f,
                sf,
                roots[0],
                ParameterMode::Borrow,
                OwnershipBindingKind::Shared,
            ),
            (
                a,
                sa,
                roots[1],
                ParameterMode::Value,
                OwnershipBindingKind::Owned,
            ),
            (
                b,
                sb,
                roots[2],
                ParameterMode::Value,
                OwnershipBindingKind::Owned,
            ),
        ] {
            let NameMarker::Present(marker) = syntax.name else {
                return None;
            };
            let symbol = name_unit
                .resolution()
                .symbols()
                .get(root.symbol().index())?;
            if name_unit.source_unit() != inputs.source_unit
                || root.source_unit() != inputs.source_unit
                || symbol.id() != root.symbol()
                || symbol.kind() != SymbolKind::ValueParameter
                || symbol.is_synthetic()
                || symbol.span() != marker
                || formal.span() != syntax.span
                || inputs.owned.binding_kind(root) != Some(kind)
                || !matches!(
                    (mode, syntax.mode_marker),
                    (ParameterMode::Borrow, None)
                        | (ParameterMode::Value, Some(ParameterModeMarker::Own(_)))
                )
            {
                return None;
            }
        }
        let ast = inputs.parsed.ast();
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = ast.expressions().get(control).ok()?.payload()
        else {
            return None;
        };
        let Statement::Expression { expression: yes } =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let Statement::Expression { expression: no } = ast.statements().get(*other).ok()?.payload()
        else {
            return None;
        };
        for (expr, root, ty) in [
            (*condition, roots[0], boolean),
            (*yes, roots[1], generic),
            (*no, roots[2], generic),
        ] {
            let node = ast.expressions().get(expr).ok()?;
            let [reference] = self.references_at(node.span()) else {
                return None;
            };
            if !matches!(node.payload(), Expression::Name)
                || reference.source_unit() != inputs.source_unit
                || reference.target() != &UnitReferenceTarget::Symbol(root)
                || inputs.typed.expression_type(self.id(expr)) != Some(ty)
                || inputs.typed.expression_category(self.id(expr))
                    != Some(ExpressionCategory::Place)
            {
                return None;
            }
        }
        let id = self.id(control);
        if inputs.typed.expression_type(id) != Some(generic)
            || inputs.typed.expression_category(id) != Some(ExpressionCategory::Temporary)
            || inputs.typed.ordinary_boolean_outcomes(self.id(*condition)) != (true, true)
            || inputs.typed.syntactic_if_outcomes(id) != (true, true)
        {
            return None;
        }
        let conditional = inputs.owned.conditional_owners()?;
        use UnitConditionalOwnerState::{Held, Moved};
        if conditional.edge(UnitConditionalOwnerEdge::Branch {
            control: id,
            branch: 0,
        }) != [(roots[1], Moved), (roots[2], Held)]
            || conditional.edge(UnitConditionalOwnerEdge::Branch {
                control: id,
                branch: 1,
            }) != [(roots[1], Held), (roots[2], Moved)]
        {
            return None;
        }
        // Reuse the same actual complementary retirement evidence consumed by
        // the worker's existing TM-X01 proof. Never admit merely by signature.
        let index = inputs.drop_index?;
        let point = UnitDropPoint::ControlTransfer(id);
        let drops = inputs.owned.drops();
        let rows = index.candidates(inputs.names, inputs.source_unit, scope, drops)?;
        let [first, second] = index.emission_rows(point, drops) else {
            return None;
        };
        if rows.len() != 2
            || !rows.contains(first)
            || !rows.contains(second)
            || !index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    scope,
                    inputs.owned.conditional_receiver_drops(),
                )?
                .is_empty()
        {
            return None;
        }
        for (row, root) in [(*first, roots[2]), (*second, roots[1])] {
            let drop = drops.get(row)?;
            let origin = name_unit
                .resolution()
                .symbols()
                .get(root.symbol().index())?
                .span();
            if drop.point() != point
                || drop.target() != UnitDropTarget::Named(root)
                || drop.value_origin() != origin
                || drop.is_conditional_temporary()
                || !conditional.drops_at(point, root)
            {
                return None;
            }
        }
        Some([f.span(), a.span(), b.span()])
    }
}

fn distinct<T: PartialEq>(xs: &[T]) -> bool {
    xs.iter().enumerate().all(|(i, x)| !xs[..i].contains(x))
}
