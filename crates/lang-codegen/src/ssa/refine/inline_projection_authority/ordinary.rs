//! Actual ordinary Refine source-to-physical plan. The entry remains closed
//! until the preceding production ownership receipt has completed dual-mode
//! validation. No synthetic construction serves as ordinary source authority.
use super::*;
use crate::ssa::{
    model::{
        Definition, EntityId, Function, FunctionId, InstructionId, LoanId, Operation, SsaTypeId,
        ValueId,
        definition::{
            PrivateInlineAuthorization, PrivateInlineConsumer, PrivateInlineParent,
            PrivateInlineReceipt,
        },
    },
    refine::{RefineInputs, RefineTypes},
};
use lang_frontend::{
    ast::ExpressionId,
    type_checking::{UnitCallableTarget, UnitItemId},
};

/// Independently frozen caller, type and direct dispatch identities. In particular
/// ordinary Function.origin is the full authored item, not its name span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FrozenOrdinaryIdentity {
    caller: FunctionId,
    caller_span: Span,
    owner: SsaTypeId,
    field: SsaTypeId,
    root_entry: Option<usize>,
    root_type: SsaTypeId,
    local_root: Option<LocalRoot>,
    callee: Option<FunctionId>,
    issued: Option<IssuedPhysical>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LocalRoot {
    declaration: Span,
    initializer: UnitExpressionId,
    initializer_span: Span,
}

/// Resolved independently from the separately sealed source evaluation
/// Slots, not from the mutable physical projection or its receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa::refine) struct IssuedPhysical {
    pub(in crate::ssa::refine) root: EntityId,
    pub(in crate::ssa::refine) index: Option<ValueId>,
    pub(in crate::ssa::refine) append: Option<ValueId>,
}
impl FrozenOrdinaryIdentity {
    pub(super) fn matches(self, receipt: &PrivateInlineReceipt, function: &Function) -> bool {
        if function.id() != self.caller
            || function.origin.span() != self.caller_span
            || receipt.owner_type != self.owner
            || receipt.field_type != self.field
        {
            return false;
        }
        let Some(issued) = self.issued else {
            return false;
        };
        let entry = function.blocks.first();
        let root_matches = match (self.root_entry, self.local_root, receipt.parent_origin) {
            (Some(expected), None, PrivateInlineParent::Parameter { entry_index }) => {
                expected == entry_index
                    && issued.index.is_none()
                    && issued.root == EntityId::Loan(receipt.parent)
                    && entry.and_then(|block| block.parameters.get(expected)) == Some(&issued.root)
            }
            (Some(expected), None, PrivateInlineParent::Element { owner, index, .. }) => {
                issued.root == owner
                    && issued.index == Some(index)
                    && entry.and_then(|block| block.parameters.get(expected)) == Some(&owner)
            }
            (
                None,
                Some(local),
                PrivateInlineParent::Element {
                    owner: owner @ EntityId::Value(_),
                    index,
                    ..
                },
            ) => {
                if issued.root != owner || issued.index != Some(index) {
                    return false;
                }
                let Some(entity) = function.entity(owner) else {
                    return false;
                };
                let Definition::InstructionResult {
                    instruction,
                    index: 0,
                } = entity.definition
                else {
                    return false;
                };
                entity.ty == crate::ssa::model::EntityType::Value(self.root_type) && function.instruction(instruction).is_some_and(|inst| inst.origin.span() == local.initializer_span && matches!(inst.operation, Operation::ContainerConstruct { container, .. } if container == self.root_type))
            }
            _ => false,
        };
        root_matches
            && match (self.callee, receipt.use_, issued.append) {
                (None, PrivateInlineConsumer::Append { element }, Some(expected)) => {
                    element == expected
                }
                (Some(expected), PrivateInlineConsumer::Direct { callee, .. }, None) => {
                    expected == callee
                }
                _ => false,
            }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa::refine) enum OrdinaryConsumer {
    Append {
        element: ExpressionId,
    },
    Direct {
        callee: FunctionId,
        parameter: usize,
    },
}
#[derive(Clone, Copy, Debug)]
pub(in crate::ssa::refine) struct OrdinaryPlan {
    pub(in crate::ssa::refine) source: PrivateSourceIdentity,
    pub(in crate::ssa::refine) call: UnitExpressionId,
    pub(in crate::ssa::refine) operand: UnitExpressionId,
    pub(in crate::ssa::refine) call_span: Span,
    pub(in crate::ssa::refine) projection_span: Span,
    pub(in crate::ssa::refine) root: UnitSymbolId,
    pub(in crate::ssa::refine) root_expression: ExpressionId,
    pub(in crate::ssa::refine) root_entry: Option<usize>,
    pub(in crate::ssa::refine) index: Option<ExpressionId>,
    pub(in crate::ssa::refine) owner: SsaTypeId,
    pub(in crate::ssa::refine) root_type: SsaTypeId,
    pub(in crate::ssa::refine) field: SsaTypeId,
    pub(in crate::ssa::refine) field_index: usize,
    pub(in crate::ssa::refine) consumer: OrdinaryConsumer,
}

impl OrdinaryPlan {
    pub(in crate::ssa::refine) fn physical_receipt(
        mut self,
        issued: IssuedPhysical,
        parent: LoanId,
        parent_origin: PrivateInlineParent,
        formation: InstructionId,
        consumer: InstructionId,
        use_: PrivateInlineConsumer,
        end: InstructionId,
    ) -> Option<PrivateInlineAuthorization> {
        if self
            .source
            .ordinary
            .as_mut()?
            .issued
            .replace(issued)
            .is_some()
        {
            return None;
        }
        let receipt = PrivateInlineReceipt {
            parent,
            parent_origin,
            owner_type: self.owner,
            field_type: self.field,
            field_index: self.field_index,
            declaration: self.source.authority.declaration,
            field_symbol: self.source.authority.field,
            nominal_span: self.source.nominal_span,
            field_span: self.source.field_span,
            projection_span: self.projection_span,
            source_call: self.call,
            call_span: self.call_span,
            formation,
            consumer,
            use_,
            end,
        };
        Some(PrivateInlineAuthorization::new(self.source, receipt))
    }

    /// Select the actual routine and exact source receipt using the already-
    /// frozen ordinary Unit plan. No scan of all typed calls/projections per
    /// function: the FE receipt proves the field, root and index identities;
    /// the physical field index is looked up then checked against the nominal
    /// signature independently of the resulting Operation.
    pub(in crate::ssa::refine) fn select(
        inputs: &RefineInputs<'_>,
        types: &RefineTypes<'_>,
    ) -> Option<Self> {
        if inputs.receiver.is_some()
            || inputs.function_owner.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
        {
            return None;
        }
        let item = inputs.function_item?;
        let function = UnitItemId::new(inputs.source_unit, item);
        let receipt = inputs.owned.vpl01_in_function(inputs.typed, function)?;
        let site = receipt.site();
        if receipt.function() != function
            || site.source != inputs.parsed.source_id()
            || site.call.source_unit() != inputs.source_unit
            || site.operand.source_unit() != inputs.source_unit
            || site.parent.source_unit() != inputs.source_unit
            || site.root.source_unit() != inputs.source_unit
            || site
                .index
                .is_some_and(|index| index.source_unit() != inputs.source_unit)
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(caller_decl) = key.target() else {
            return None;
        };
        if key.is_specialized() {
            return None;
        }
        let caller = *inputs.function_ids.get(key)?;
        let declarations = inputs.names.names().index().declarations();
        let caller_row = declarations.get(caller_decl.index())?;
        if caller_row.id() != caller_decl
            || caller_row.root() != item
            || caller_row.source_unit() != inputs.source_unit
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let caller_span = ast.items().get(item).ok()?.span();
        if caller_span != inputs.span {
            return None;
        }
        let nodes = ast.expressions();
        let call_node = nodes.get(site.call.expression()).ok()?;
        let call_span = call_node.span();
        let projection_node = nodes.get(site.operand.expression()).ok()?;
        let projection_span = projection_node.span();
        if call_span != receipt.end()
            || !matches!(projection_node.payload(), Expression::Member { receiver, safe: false, .. } if *receiver == site.parent.expression())
            || call_span.start() > projection_span.start()
            || projection_span.end() > call_span.end()
        {
            return None;
        }
        let Expression::Call {
            callee, arguments, ..
        } = call_node.payload()
        else {
            return None;
        };
        let owner = inputs.typed.expression_type(site.parent)?;
        let field_ty = inputs.typed.expression_type(site.operand)?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments: generic,
        } = inputs.typed.types().get(owner)?
        else {
            return None;
        };
        if *declaration != site.declaration || !generic.is_empty() {
            return None;
        }
        let nominal = inputs
            .typed
            .signatures()
            .declaration(site.declaration)?
            .nominal()?;
        if nominal.kind() != NominalKind::ValueClass || !nominal.type_parameters().is_empty() {
            return None;
        }
        let field_index = *types.field_indices.get(&(owner, site.field))?;
        let typed_field = nominal.fields().get(field_index)?;
        if typed_field.symbol() != site.field || typed_field.ty() != field_ty {
            return None;
        }
        let nominal_span = declarations.get(site.declaration.index())?.name_span();
        let field_span = typed_field.span();
        let owner_physical = *types.type_ids.get(&owner)?;
        let field_physical = *types.type_ids.get(&field_ty)?;
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let unit = inputs.typed.types().builtin(BuiltinType::Unit)?;
        if inputs.typed.expression_type(site.call) != Some(unit) {
            return None;
        }
        let root_ty = inputs.typed.symbol_type(site.root)?;
        let root_entry = inputs
            .parameters
            .iter()
            .position(|&symbol| symbol == site.root);
        if root_entry.is_some_and(|index| inputs.modes.get(index) != Some(&ParameterMode::Inout)) {
            return None;
        }
        let (root_expression, index, parent) = if let Some(index) = site.index {
            let node = nodes.get(site.parent.expression()).ok()?;
            let Expression::Index {
                receiver,
                index: written,
            } = node.payload()
            else {
                return None;
            };
            if *written != index.expression()
                || inputs.typed.expression_type(index) != Some(int)
                || !matches!(inputs.typed.types().get(root_ty), Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::MutableList, arguments }) if arguments.as_slice() == [owner])
            {
                return None;
            }
            (
                *receiver,
                Some(*written),
                Parent::Element {
                    root: site.root,
                    element: site.parent,
                    index,
                },
            )
        } else {
            if root_entry.is_none() || root_ty != owner {
                return None;
            }
            (site.parent.expression(), None, Parent::Parameter(site.root))
        };
        let root_node = nodes.get(root_expression).ok()?;
        let root_span = root_node.span();
        if !matches!(root_node.payload(), Expression::Name)
            || inputs.references.get(&(root_span.start(), root_span.end())) != Some(&site.root)
        {
            return None;
        }
        let root_physical = *types.type_ids.get(&root_ty)?;
        let local_root = if root_entry.is_none() {
            let (declaration, initializer, initializer_span) = receipt.local_formation()?;
            let symbol = inputs
                .names
                .names()
                .source_units()
                .get(site.root.source_unit().index())?
                .resolution()
                .symbols()
                .get(site.root.symbol().index())?;
            if initializer.source_unit() != inputs.source_unit
                || declaration != symbol.span()
                || initializer_span != nodes.get(initializer.expression()).ok()?.span()
                || initializer_span.end() > call_span.start()
                || inputs.typed.expression_type(initializer) != Some(root_ty)
            {
                return None;
            }
            Some(LocalRoot {
                declaration,
                initializer,
                initializer_span,
            })
        } else {
            if receipt.local_formation().is_some() {
                return None;
            }
            None
        };

        let (consumer, use_, callee_span, callee_id) = if receipt.receiver() {
            let callee_node = nodes.get(*callee).ok()?;
            if !matches!(callee_node.payload(), Expression::Member { receiver, safe: false, .. } if *receiver == site.operand.expression())
            {
                return None;
            }
            let [argument] = arguments.as_slice() else {
                return None;
            };
            let element = UnitExpressionId::new(inputs.source_unit, argument.value);
            if argument.mode_marker.is_some()
                || argument.named_prefix.is_some()
                || inputs.typed.expression_type(element) != Some(int)
                || !inputs.owned.call_argument_completed(element)
            {
                return None;
            }
            (
                OrdinaryConsumer::Append {
                    element: argument.value,
                },
                Use::Append,
                None,
                None,
            )
        } else {
            let desc = inputs.typed.call(site.call)?;
            let UnitCallTarget::Declaration(target) = desc.target() else {
                return None;
            };
            if desc.receiver().is_some()
                || desc.return_type() != unit
                || desc.borrow_return().is_some()
                || desc.aborts()
                || !desc.instance().type_arguments().is_empty()
                || desc.arguments().len() != arguments.len()
            {
                return None;
            }
            let mut selected = None;
            for formal in desc.arguments() {
                let argument = arguments.get(formal.argument_index())?;
                let expression = UnitExpressionId::new(inputs.source_unit, argument.value);
                if !inputs.owned.call_argument_completed(expression) {
                    return None;
                }
                if formal.mode() == ParameterMode::Inout {
                    if expression != site.operand
                        || formal.parameter_type() != field_ty
                        || selected.replace(formal.parameter_index()).is_some()
                    {
                        return None;
                    }
                } else if formal.mode() != ParameterMode::Value
                    || formal.parameter_type() != int
                    || inputs.typed.expression_type(expression) != Some(int)
                {
                    return None;
                }
            }
            let parameter = selected?;
            let token = inputs
                .source_plan
                .registered_direct_source(inputs.source_token, site.call)?;
            let key = inputs.source_plan.source(token)?;
            if key.target() != UnitCallableTarget::Declaration(target) || key.is_specialized() {
                return None;
            }
            let callee = *inputs.function_ids.get(key)?;
            let target_row = declarations.get(target.index())?;
            // This first slice is an ordinary same-source call only. The
            // physical origin is the authored full item, not the name label.
            if target_row.id() != target || target_row.source_unit() != inputs.source_unit {
                return None;
            }
            let callee_span = ast.items().get(target_row.root()).ok()?.span();
            (
                OrdinaryConsumer::Direct { callee, parameter },
                Use::Direct { target, parameter },
                Some(callee_span),
                Some(callee),
            )
        };
        let source = PrivateSourceIdentity {
            authority: Authority {
                call: site.call,
                call_span,
                begin: receipt.begin(),
                operand: site.operand,
                parent_expression: site.parent,
                parent,
                owner,
                declaration: site.declaration,
                field: site.field,
                field_index,
                target: field_ty,
                use_,
            },
            nominal_span,
            field_span,
            projection_span,
            callee_span,
            ordinary: Some(FrozenOrdinaryIdentity {
                caller,
                caller_span,
                owner: owner_physical,
                field: field_physical,
                root_entry,
                root_type: root_physical,
                local_root,
                callee: callee_id,
                issued: None,
            }),
        };
        Some(Self {
            source,
            call: site.call,
            operand: site.operand,
            call_span,
            projection_span,
            root: site.root,
            root_expression,
            root_entry,
            index,
            owner: owner_physical,
            root_type: root_physical,
            field: field_physical,
            field_index,
            consumer,
        })
    }
}

/// Method-only mutation fixture: source identity comes from the real ordinary
/// FE receipt, while the deliberately hand-emitted SSA tests that replacing
/// both the mutable physical receipt and operation cannot change issued IDs.
/// This does not certify the ordinary Builder or open the ordinary selector.
pub(in crate::ssa) fn attach_test_issued_local(
    mut source: PrivateSourceIdentity,
    proof: &lang_frontend::ownership_checking::UnitVpl01Receipt,
    caller: FunctionId,
    caller_span: Span,
    types: (SsaTypeId, SsaTypeId, SsaTypeId),
    root: EntityId,
    index: ValueId,
    append: ValueId,
) -> Option<PrivateSourceIdentity> {
    let (declaration, initializer, initializer_span) = proof.local_formation()?;
    let site = proof.site();
    if source.authority.call != site.call
        || source.authority.operand != site.operand
        || source.authority.declaration != site.declaration
        || source.authority.field != site.field
        || !matches!(source.authority.parent, Parent::Element { root, index, .. } if root == site.root && Some(index) == site.index)
        || !proof.receiver()
    {
        return None;
    }
    source.ordinary = Some(FrozenOrdinaryIdentity {
        caller,
        caller_span,
        owner: types.0,
        field: types.1,
        root_entry: None,
        root_type: types.2,
        local_root: Some(LocalRoot {
            declaration,
            initializer,
            initializer_span,
        }),
        callee: None,
        issued: Some(IssuedPhysical {
            root,
            index: Some(index),
            append: Some(append),
        }),
    });
    Some(source)
}
