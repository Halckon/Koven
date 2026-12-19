//! 安全调用可信扩展属性（`r?.prop`）的 `ssa::refine` 子集准入。
use lang_frontend::{
    ast::ExpressionId,
    parser::Expression,
    type_checking::{ParameterMode, UnitCallReceiverOrigin, UnitCallTarget, UnitTypeKind},
};

use super::Checker;

impl Checker<'_, '_> {
    pub(super) fn safe_extension_property(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
    ) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.call(id) else {
            return false;
        };
        if !descriptor.arguments().is_empty() {
            return false;
        }
        let is_extension_property = match descriptor.target() {
            UnitCallTarget::Declaration(decl) => self
                .inputs
                .typed
                .signatures()
                .declaration(decl)
                .and_then(|sig| sig.callable())
                .and_then(|callable| callable.trusted_extension())
                .is_some_and(|binding| binding.is_property()),
            _ => false,
        };
        if !is_extension_property {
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
        let receiver_matches = receiver_ty == inner_ty
            || matches!(
                self.kind(receiver_ty),
                Some(UnitTypeKind::Nullable(inner)) if self.c(*inner) == inner_ty
            );
        let getter_return_ty = self.c(descriptor.return_type());
        let Some(result_ty) = self.expression_type(expression) else {
            return false;
        };
        if !receiver_matches
            || !self.storage_type(receiver_ty)
            || !self.storage_type(inner_ty)
            || !self.storage_type(getter_return_ty)
            || !self.storage_type(result_ty)
        {
            return false;
        }
        self.note_nullable(receiver_ty);
        self.note_nullable(result_ty);
        self.migrated = true;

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
                if self.copyability_of(receiver_ty)
                    == lang_frontend::type_checking::Copyability::MoveOnly
                {
                    return receiver_ty == inner_ty
                        && fact.symbol() == symbol
                        && self.known.contains(&symbol)
                        && self.view_symbols.contains(&symbol);
                }
                return self.expression(receiver);
            }
            if self.parameter_mode(symbol) == Some(ParameterMode::Borrow)
                && self.copyability_of(receiver_ty)
                    == lang_frontend::type_checking::Copyability::MoveOnly
            {
                return self.known.contains(&symbol)
                    && (receiver_ty == inner_ty
                        || self.inputs.borrowed_nullable_class_inner(symbol) == Some(inner_ty)
                        || self.inputs.is_nullable_string(receiver_ty));
            }
        }
        self.expression(receiver)
    }
}
