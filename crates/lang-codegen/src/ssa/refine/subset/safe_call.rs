//! 安全方法调用（`r?.method(args...)`）的 `ssa::refine` 子集准入。
use lang_frontend::{
    ast::ExpressionId,
    parser::Expression,
    type_checking::{
        CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallReceiverOrigin, UnitCallTarget, UnitTypeKind,
    },
};

use super::Checker;

impl Checker<'_, '_> {
    pub(super) fn safe_call(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        values: &[ExpressionId],
    ) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.call(id).cloned() else {
            return false;
        };
        if values.is_empty()
            && let Some(inner_ty) = descriptor
                .receiver()
                .and_then(|r| self.inputs.concrete(r.ty()))
            && let Some((operand, builtin)) = crate::ssa::lowering_support::builtin_display_call(
                self.inputs.typed,
                &descriptor,
                Some(inner_ty),
            )
            && builtin != lang_frontend::type_checking::BuiltinType::String
        {
            if operand.source_unit() != self.inputs.source_unit || operand.expression() != receiver {
                return false;
            }
            let Some(receiver_ty) = self.expression_type(receiver) else {
                return false;
            };
            let non_null = receiver_ty == inner_ty;
            let receiver_matches = non_null
                || matches!(
                    self.kind(receiver_ty),
                    Some(UnitTypeKind::Nullable(inner)) if self.c(*inner) == inner_ty
                );
            let return_ty = self.c(descriptor.return_type());
            let Some(result_ty) = self.expression_type(expression) else {
                return false;
            };
            if !receiver_matches
                || !self.storage_type(receiver_ty)
                || !self.storage_type(inner_ty)
                || !self.storage_type(return_ty)
                || !self.storage_type(result_ty)
            {
                return false;
            }
            self.note_nullable(receiver_ty);
            self.note_nullable(result_ty);
            self.migrated = true;
            return self.expression(receiver);
        }
        if descriptor.arguments().len() != values.len()
            || !matches!(
                descriptor.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
            || descriptor.aborts()
            || descriptor.prints_line()
            || descriptor.text_primitive().is_some()
            || descriptor.result_source() != CallableResultSource::Owned
            || self
                .inputs
                .source_plan
                .scoped_site(self.inputs.source_token, id)
                .is_some()
            || self.inputs.owned.pending_owned_callable_at(id).is_some()
            || self.inputs.owned.callback_cleanup(id).is_some()
            || self.inputs.owned.named_callable_cleanup(id).is_some()
            || self.inputs.owned.computed_callee_cleanup(id).is_some()
        {
            return false;
        }
        let Some(rec) = descriptor.receiver() else {
            return false;
        };
        if rec.mode() != ParameterMode::Borrow
            || rec.origin() != UnitCallReceiverOrigin::Expression(self.id(receiver))
        {
            return false;
        }
        let Some(key) = self
            .inputs
            .source_plan
            .call_site(self.inputs.source_token, id)
            .and_then(|site| site.dispatch_key())
        else {
            return false;
        };
        if !self.inputs.function_ids.contains_key(key) {
            return false;
        }
        let Some(receiver_ty) = self.expression_type(receiver) else {
            return false;
        };
        let inner_ty = self.c(rec.ty());
        let non_null = receiver_ty == inner_ty;
        let receiver_matches = non_null
            || matches!(
                self.kind(receiver_ty),
                Some(UnitTypeKind::Nullable(inner)) if self.c(*inner) == inner_ty
            );
        let return_ty = self.c(descriptor.return_type());
        let Some(result_ty) = self.expression_type(expression) else {
            return false;
        };
        if !receiver_matches
            || !self.storage_type(receiver_ty)
            || !self.storage_type(inner_ty)
            || !(self.unit(return_ty) || self.nothing(return_ty) || self.storage_type(return_ty))
            || !self.storage_type(result_ty)
        {
            return false;
        }
        self.note_nullable(receiver_ty);
        self.note_nullable(result_ty);
        self.migrated = true;

        if !self.safe_call_receiver(receiver, receiver_ty, inner_ty, non_null) {
            return false;
        }

        let mut sorted_args: Vec<_> = descriptor.arguments().iter().collect();
        sorted_args.sort_by_key(|arg| arg.argument_index());
        for arg in sorted_args {
            let Some(&value_expr) = values.get(arg.argument_index()) else {
                return false;
            };
            let param_ty = self.c(arg.parameter_type());
            if !(self.unit(param_ty) || self.storage_type(param_ty)) {
                return false;
            }
            if !self.safe_call_argument(value_expr, arg.mode(), param_ty, non_null) {
                return false;
            }
        }
        true
    }

    fn safe_call_receiver(
        &mut self,
        receiver: ExpressionId,
        receiver_ty: lang_frontend::type_checking::UnitTypeId,
        inner_ty: lang_frontend::type_checking::UnitTypeId,
        non_null: bool,
    ) -> bool {
        let root = self.ungrouped(receiver);
        if matches!(
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(root)
                .map(|node| node.payload()),
            Ok(Expression::Name)
        ) && let Some(symbol) = self.reference(root)
        {
            if let Some(fact) = self.inputs.typed.non_null_use(self.id(root)) {
                if self.copyability_of(receiver_ty) == Copyability::MoveOnly {
                    return non_null
                        && fact.symbol() == symbol
                        && self.known.contains(&symbol)
                        && self.view_symbols.contains(&symbol);
                }
                return self.expression(receiver);
            }
            if self.parameter_mode(symbol) == Some(ParameterMode::Borrow)
                && self.copyability_of(receiver_ty) == Copyability::MoveOnly
            {
                return self.known.contains(&symbol)
                    && (non_null
                        || self.inputs.borrowed_nullable_class_inner(symbol) == Some(inner_ty)
                        || self.inputs.is_nullable_string(receiver_ty));
            }
        }
        if self.copyability_of(receiver_ty) == Copyability::MoveOnly
            && self
                .inputs
                .typed
                .aggregate_projection(self.id(root))
                .is_some_and(|projection| {
                    projection.kind()
                        == lang_frontend::type_checking::UnitAggregateProjectionKind::Field
                })
        {
            return self.shared_field_read_type(receiver, None) == Some(receiver_ty);
        }
        self.expression(receiver)
    }

    fn safe_call_argument(
        &mut self,
        value_expr: ExpressionId,
        mode: ParameterMode,
        param_ty: lang_frontend::type_checking::UnitTypeId,
        non_null: bool,
    ) -> bool {
        if self
            .inputs
            .typed
            .expression_falls_through(self.id(value_expr))
            == Some(false)
        {
            return self.expression(value_expr);
        }
        match mode {
            ParameterMode::Inout => false,
            ParameterMode::Value => {
                // 可空 receiver 的非空边为条件分支：避免在此边移动外层 MoveOnly 具名局部，
                // 防止空边与非空边对同一局部产生非对称所有权状态。
                if !non_null
                    && self.copyability_of(param_ty) == Copyability::MoveOnly
                    && self.inputs.typed.expression_category(self.id(value_expr))
                        != Some(ExpressionCategory::Temporary)
                {
                    return false;
                }
                (self.unit(param_ty) || self.adaptable(value_expr, param_ty))
                    && self.expression(value_expr)
            }
            ParameterMode::Borrow => {
                let root = self.ungrouped(value_expr);
                if matches!(
                    self.inputs
                        .parsed
                        .ast()
                        .expressions()
                        .get(root)
                        .map(|node| node.payload()),
                    Ok(Expression::Name)
                ) && let Some(symbol) = self.reference(root)
                    && self.copyability_of(param_ty) == Copyability::MoveOnly
                {
                    if let Some(fact) = self.inputs.typed.non_null_use(self.id(root)) {
                        return fact.symbol() == symbol
                            && self.known.contains(&symbol)
                            && self.view_symbols.contains(&symbol)
                            && self.c(fact.narrowed_type()) == param_ty;
                    }
                    if self.parameter_mode(symbol) == Some(ParameterMode::Borrow) {
                        return self.known.contains(&symbol)
                            && self.symbol_type(symbol) == Some(param_ty);
                    }
                }
                self.expression_type(value_expr) == Some(param_ty) && self.expression(value_expr)
            }
        }
    }
}
