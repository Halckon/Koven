//! Independent exact ordinary indexed lexical receipt consumer.
use super::*;
use crate::ssa::refine::{RefineBody, RefineInputs};
use lang_frontend::{
    ownership_checking::{
        BorrowBindingStorage, UnitIndexedLexicalBorrow, UnitIterationCleanupAction, UnitLoanAction,
        UnitLoweringFacts,
    },
    parser::{
        Expression, FunctionBody, FunctionForm, IntegerLiteralKind, Item, LiteralKind, NameMarker,
        Statement, VariableKind,
    },
    type_checking::{
        BuiltinType, CompilationUnitTypes, ContainerConstructionKind, IntrinsicTypeConstructor,
        ParameterMode, SequentialContainerKind, UnitAggregateProjectionReceiver, UnitItemId,
        UnitTypeKind,
    },
};
type Unique<K, V> = HashMap<K, Option<V>>;
fn insert<K: Eq + std::hash::Hash, V>(rows: &mut Unique<K, V>, key: K, value: V) {
    rows.entry(key)
        .and_modify(|row| *row = None)
        .or_insert(Some(value));
}
fn unique<K: Eq + std::hash::Hash, V: Copy>(rows: &Unique<K, V>, key: K) -> Option<V> {
    rows.get(&key).copied().flatten()
}

#[derive(Default)]
pub(super) struct Rows {
    catalogs: Unique<SourceUnitId, usize>,
    action_ends: Unique<UnitSymbolId, (usize, usize)>,
    action_drops: Unique<UnitSymbolId, (usize, usize)>,
    bindings: Unique<UnitSymbolId, usize>,
    ends: Unique<UnitSymbolId, usize>,
    formed: Unique<UnitSymbolId, ()>,
    elements: Unique<UnitExpressionId, usize>,
    calls: Unique<UnitExpressionId, usize>,
}
impl Rows {
    fn new(owned: &dyn UnitLoweringFacts, typed: &CompilationUnitTypes) -> Self {
        let mut rows = Self::default();
        for (c, catalog) in owned.loan_action_observations().iter().enumerate() {
            insert(&mut rows.catalogs, catalog.source(), c);
            for (i, row) in catalog.actions().iter().enumerate() {
                match row {
                    UnitLoanAction::BorrowBindingEnd(end) => {
                        insert(&mut rows.action_ends, end.binding(), (c, i))
                    }
                    UnitLoanAction::Cleanup {
                        action: UnitIterationCleanupAction::Drop(drop),
                        ..
                    } => {
                        if let UnitDropTarget::Named(owner) = drop.target() {
                            insert(&mut rows.action_drops, owner, (c, i));
                        }
                    }
                    _ => {}
                }
            }
        }
        for (i, row) in owned.borrow_results().bindings().iter().enumerate() {
            insert(&mut rows.bindings, row.binding(), i);
        }
        for (i, row) in owned.borrow_results().ends().iter().enumerate() {
            insert(&mut rows.ends, row.binding(), i);
        }
        for root in owned.formed_owned_locals() {
            insert(&mut rows.formed, *root, ());
        }
        for (i, row) in typed.element_places().iter().enumerate() {
            insert(&mut rows.elements, row.expression(), i);
        }
        for (i, row) in typed.calls().iter().enumerate() {
            insert(&mut rows.calls, row.expression(), i);
        }
        rows
    }
}

impl RefineDropIndex {
    pub(in crate::ssa::refine) fn validate_indexed_lexical(
        &self,
        inputs: &RefineInputs<'_>,
        proof: &UnitIndexedLexicalBorrow,
    ) -> Option<()> {
        let owned = inputs.owned;
        let typed = inputs.typed;
        let unit = inputs.source_unit;
        let item = UnitItemId::new(unit, inputs.function_item?);
        if proof.function() != item
            || proof.source() != inputs.parsed.source_id()
            || proof.owner().source_unit() != unit
            || proof.binding().source_unit() != unit
            || proof.initializer().source_unit() != unit
            || proof.output().source_unit() != unit
            || inputs.constant_owned.is_some()
            || inputs.function_owner.is_some()
            || inputs.receiver.is_some()
            || !inputs.parameters.is_empty()
            || !inputs.modes.is_empty()
            || !inputs.substitutions.is_empty()
            || inputs.static_self.is_some()
        {
            return None;
        }
        let rows = self.indexed_lexical.get_or_init(|| Rows::new(owned, typed));
        let point = UnitDropPoint::AfterStatement(proof.output());
        let c = unique(&rows.catalogs, unit)?;
        let catalog = owned.loan_action_observations().get(c)?;
        if catalog.source() != unit {
            return None;
        }
        let (ec, ei) = unique(&rows.action_ends, proof.binding())?;
        let (dc, di) = unique(&rows.action_drops, proof.owner())?;
        if ec != c
            || dc != c
            || ei >= di
            || catalog.action_id(ei).as_ref() != Some(&proof.actions()[0])
            || catalog.action_id(di).as_ref() != Some(&proof.actions()[1])
        {
            return None;
        }
        let end = owned
            .borrow_results()
            .ends()
            .get(unique(&rows.ends, proof.binding())?)?;
        let drop = self.unique_named_drop(proof.owner(), owned.drops())?;
        let binding = owned
            .borrow_results()
            .bindings()
            .get(unique(&rows.bindings, proof.binding())?)?;
        if end.binding() != proof.binding()
            || end.point() != point
            || drop.point() != point
            || drop.value_origin() != proof.owner_origin()
            || drop.is_conditional_temporary()
            || binding.binding() != proof.binding()
            || binding.initializer() != proof.initializer()
            || binding.storage() != BorrowBindingStorage::BorrowedStorage
            || binding.marker_span() != proof.marker()
            || binding.parent().is_some()
            || binding.source_loan().is_some()
            || binding.upstream_range_source().is_some()
            || binding.is_cursor()
            || !matches!(binding.origin(),UnitLoanTarget::Place(root) if root.is_root() && root.root()==proof.owner())
            || !matches!(catalog.action(&proof.actions()[0]),Some(UnitLoanAction::BorrowBindingEnd(row)) if row==end)
            || !matches!(catalog.action(&proof.actions()[1]),Some(UnitLoanAction::Cleanup{point:actual,action:UnitIterationCleanupAction::Drop(row)}) if *actual==point && row==drop)
            || unique(&rows.formed, proof.owner()).is_none()
        {
            return None;
        }
        let address = proof.address();
        let [middle, leaf] = proof.fields();
        for id in [
            address.expression(),
            address.receiver(),
            address.index(),
            middle.expression(),
            leaf.expression(),
            proof.formation(),
        ] {
            if id.source_unit() != unit {
                return None;
            }
        }
        if typed
            .element_places()
            .get(unique(&rows.elements, address.expression())?)?
            != &address
            || address.container() != SequentialContainerKind::List
            || address.is_mutable()
            || self.r06_projection(typed, middle.expression())? != &middle
            || self.r06_projection(typed, leaf.expression())? != &leaf
            || middle.receiver()
                != UnitAggregateProjectionReceiver::Expression(address.expression())
            || leaf.receiver() != UnitAggregateProjectionReceiver::Expression(middle.expression())
            || leaf.expression() != proof.initializer()
            || typed.types().builtin(BuiltinType::String) != Some(leaf.ty())
            || typed.symbol_type(proof.binding()) != Some(leaf.ty())
        {
            return None;
        }
        let root_ty = typed.symbol_type(proof.owner())?;
        let UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::List,
            arguments,
        } = typed.types().get(root_ty)?
        else {
            return None;
        };
        if arguments.as_slice() != [address.element_type()]
            || typed.is_resource_type(root_ty) != Some(false)
            || typed.expression_type(address.receiver()) != Some(root_ty)
            || typed.expression_type(address.expression()) != Some(address.element_type())
        {
            return None;
        }
        let formation = self.r06_container(typed, proof.formation())?;
        if formation.kind() != ContainerConstructionKind::ListForm
            || formation.container() != SequentialContainerKind::List
            || formation.container_type() != root_ty
            || formation.element_type() != address.element_type()
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let node = |id: UnitExpressionId| {
            let node = ast.expressions().get(id.expression()).ok()?;
            (node.span().source_id() == proof.source()
                && inputs.span.source_id() == proof.source()
                && inputs.span.start() <= node.span().start()
                && node.span().end() <= inputs.span.end())
            .then_some(node)
        };
        let reference = |id: UnitExpressionId| {
            let row = node(id)?;
            if !matches!(row.payload(), Expression::Name) {
                return None;
            }
            inputs
                .references
                .get(&(row.span().start(), row.span().end()))
                .copied()
        };
        let Expression::Index { receiver, index } = node(address.expression())?.payload() else {
            return None;
        };
        if address.receiver().expression() != *receiver
            || address.index().expression() != *index
            || reference(address.receiver()) != Some(proof.owner())
        {
            return None;
        }
        let literal = node(address.index())?;
        if !matches!(
            literal.payload(),
            Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
        ) || typed.expression_type(address.index()) != typed.types().builtin(BuiltinType::Int)
            || inputs
                .sources
                .slice(literal.span())
                .ok()?
                .parse::<u32>()
                .ok()
                != Some(proof.index())
        {
            return None;
        }
        let Expression::Member {
            receiver: mr,
            safe: false,
            ..
        } = node(middle.expression())?.payload()
        else {
            return None;
        };
        let Expression::Member {
            receiver: lr,
            safe: false,
            ..
        } = node(leaf.expression())?.payload()
        else {
            return None;
        };
        if *mr != address.expression().expression() || *lr != middle.expression().expression() {
            return None;
        }
        let body = ast.items().get(item.item()).ok()?;
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    body: FunctionBody::Block(body),
                    ..
                },
            ..
        } = body.payload()
        else {
            return None;
        };
        if !type_parameters.is_empty()
            || !parameters.is_empty()
            || !matches!(inputs.body,RefineBody::Block(actual) if actual==*body)
        {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [os, bs, output] = elements.as_slice() else {
            return None;
        };
        if *output != proof.output().statement() {
            return None;
        }
        let local = |id| {
            let Statement::LocalVariable { declaration } = ast.statements().get(id).ok()?.payload()
            else {
                return None;
            };
            ast.items().get(*declaration).ok().map(|row| row.payload())
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(owner_name),
            initializer,
            ..
        } = local(*os)?
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::BorrowVal(marker),
            name: NameMarker::Present(binding_name),
            initializer: borrow_init,
            ..
        } = local(*bs)?
        else {
            return None;
        };
        let names = inputs.names.names().source_units().get(unit.index())?;
        let owner = names
            .resolution()
            .symbols()
            .get(proof.owner().symbol().index())?;
        let b = names
            .resolution()
            .symbols()
            .get(proof.binding().symbol().index())?;
        if names.source_unit() != unit
            || owner.id() != proof.owner().symbol()
            || b.id() != proof.binding().symbol()
            || owner.span() != *owner_name
            || *owner_name != proof.owner_origin()
            || b.span() != *binding_name
            || *marker != proof.marker()
            || *initializer != proof.formation().expression()
            || *borrow_init != proof.initializer().expression()
        {
            return None;
        }
        let Statement::Expression { expression } = ast.statements().get(*output).ok()?.payload()
        else {
            return None;
        };
        let output_id = UnitExpressionId::new(unit, *expression);
        let Expression::Call { arguments, .. } = node(output_id)?.payload() else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let desc = typed.calls().get(unique(&rows.calls, output_id)?)?;
        (desc.expression()==output_id && desc.prints_line() && desc.receiver().is_none() &&
            matches!(desc.arguments(),[arg] if arg.mode()==ParameterMode::Borrow && arg.argument_index()==0) &&
            reference(UnitExpressionId::new(unit,arg.value))==Some(proof.binding())).then_some(())
    }
}
