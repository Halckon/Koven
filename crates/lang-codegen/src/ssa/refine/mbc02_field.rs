//! Exact immutable input for an ordinary direct Map callback thunk. The Unit's
//! general drop index is not passed into the thunk.
use super::{RefineDropIndex, RefineThunk};
use lang_frontend::{
    name_resolution::{UnitReferenceTarget, UnitSymbolId, ValidatedCompilationUnitNames},
    ownership_checking::{
        ClosureCaptureMode, LoanKind, UnitCallableOrigin, UnitDropPoint, UnitLoanTarget,
        UnitLoweringFacts, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::{Expression, Item, NameMarker, ParsedFile, Statement, VariableKind},
    source::Span,
    type_checking::{
        BuiltinType, CallableResultSource, CompilationUnitTypes, Copyability, ExpressionCategory,
        IntrinsicTypeConstructor, NominalKind, ParameterMode, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId,
        UnitTypeId, UnitTypeKind,
    },
};

#[derive(Clone, Debug)]
pub(in crate::ssa) struct Receipt {
    pub(super) call: UnitExpressionId,
    pub(super) operand: UnitExpressionId,
    pub(super) receiver: UnitExpressionId,
    pub(super) formal: UnitSymbolId,
    pub(super) field: UnitSymbolId,
    pub(super) owner: UnitTypeId,
    pub(super) target: UnitTypeId,
    pub(super) begin: Span,
}

impl Receipt {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::ssa) fn nominate(
        thunk: &RefineThunk,
        parsed: &ParsedFile,
        names: &ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
        index: &RefineDropIndex,
        parameters: &[UnitSymbolId],
        modes: &[ParameterMode],
        returns: UnitTypeId,
    ) -> Option<Self> {
        let action = thunk.expression;
        let unit_source = action.source_unit();
        let map = index.mbc02_action(typed, action)?;
        let query = map.expression();
        let [formal] = parameters else {
            return None;
        };
        let string = typed.types().builtin(BuiltinType::String)?;
        let unit = typed.types().builtin(BuiltinType::Unit)?;
        let names = names.names();
        if thunk.enclosing.is_some()
            || thunk.direct_capture_call.is_some()
            || returns != unit
            || modes != [ParameterMode::Borrow]
            || thunk.captures.len() > 1
            || formal.source_unit() != unit_source
            || query.source_unit() != unit_source
            || map.receiver().source_unit() != unit_source
            || map.key().source_unit() != unit_source
            || typed.symbol_type(*formal) != Some(map.value_type())
            || typed.expression_type(action) != Some(map.action_type())
            || !owned.lambda_was_entered(action)
            || index
                .mbc02_origin(owned.callable_origins()?, action)?
                .origin()
                != UnitCallableOrigin::Lambda(action)
            || !owned.call_argument_completed(map.key())
            || !owned.call_argument_completed(action)
            || !owned.call_site_was_entered(query)
            || owned.call_may_dispatch(query) != Some(true)
        {
            return None;
        }
        let UnitTypeKind::Function {
            parameters: signature,
            return_type,
            move_only: false,
        } = typed.types().get(map.action_type())?
        else {
            return None;
        };
        let [parameter] = signature.as_slice() else {
            return None;
        };
        if parameter.mode() != ParameterMode::Borrow
            || parameter.ty() != map.value_type()
            || *return_type != unit
        {
            return None;
        }
        let ast = parsed.ast();
        let qualify = |id| UnitExpressionId::new(unit_source, id);
        let node = |id: UnitExpressionId| {
            (id.source_unit() == unit_source)
                .then(|| ast.expressions().get(id.expression()).ok())
                .flatten()
        };
        let reference = |span| {
            let [row] = names.references_at(unit_source, span) else {
                return None;
            };
            let UnitReferenceTarget::Symbol(symbol) = row.target() else {
                return None;
            };
            Some(*symbol)
        };
        let lambda = node(action)?;
        let Expression::Lambda {
            parameters: authored,
            arrow_span: Some(_),
            body,
            ..
        } = lambda.payload()
        else {
            return None;
        };
        let [formal_span] = authored.as_slice() else {
            return None;
        };
        if *body != thunk.body
            || !names
                .source_units()
                .get(unit_source.index())?
                .resolution()
                .symbols()
                .get(formal.symbol().index())
                .is_some_and(|symbol| {
                    symbol.span() == *formal_span
                        && symbol.kind()
                            == lang_frontend::name_resolution::SymbolKind::LambdaParameter
                })
        {
            return None;
        }
        let map_node = node(map.receiver())?;
        let query_node = node(query)?;
        let Expression::Call {
            callee, arguments, ..
        } = query_node.payload()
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
        let [key, callback] = arguments.as_slice() else {
            return None;
        };
        if *receiver != map.receiver().expression()
            || key.value != map.key().expression()
            || callback.value != action.expression()
            || arguments
                .iter()
                .any(|arg| arg.mode_marker.is_some() || arg.named_prefix.is_some())
            || !matches!(map_node.payload(), Expression::Name)
        {
            return None;
        }
        let map_root = reference(map_node.span())?;
        let map_loan = index.exact_call_loan(query, map.receiver(), owned.loans())?;
        let map_receiver = index.mbc02_receiver(owned.receiver_facts(), query)?;
        let map_type = typed.expression_type(map.receiver())?;
        if !matches!(typed.types().get(map_type), Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap,
            arguments,
        }) if arguments.as_slice() == [map.key_type(), map.value_type()])
            || typed.symbol_type(map_root) != Some(map_type)
            || map_receiver.receiver_type() != map_type
            || map_loan.kind() != LoanKind::Shared
            || map_loan.begin_span() != map_node.span()
            || map_loan.end_span() != query_node.span()
            || map_receiver.source() != UnitCallReceiverOrigin::Expression(map.receiver())
            || map_receiver.kind() != UnitReceiverOwnershipKind::SharedLoan
            || map_receiver.is_receiver_reservation()
            || map_receiver.activation_point().is_some()
            || map_receiver.begin_span() != map_loan.begin_span()
            || map_receiver.end_span() != map_loan.end_span()
            || !matches!((map_loan.target(), map_receiver.target()),
                (UnitLoanTarget::Place(place), UnitReceiverOwnershipTarget::Place(receiver))
                if place == receiver && place.is_root() && place.root() == map_root)
        {
            return None;
        }
        let captured = match thunk.captures.as_slice() {
            [] => None,
            [capture]
                if capture.ty == string
                    && capture.mode == ClosureCaptureMode::Shared
                    && capture.borrow_kind == Some(LoanKind::Shared)
                    && !capture.captured_view
                    && capture.callable_view.is_none()
                    && capture.symbol != *formal
                    && capture.symbol != map_root
                    && capture.symbol.source_unit() == unit_source =>
            {
                Some(capture.symbol)
            }
            _ => return None,
        };
        let Statement::LambdaBody { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        if elements.len() != 1 + usize::from(captured.is_some()) {
            return None;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(map.value_type())?
        else {
            return None;
        };
        let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
        if !arguments.is_empty()
            || !nominal.type_parameters().is_empty()
            || nominal.kind() != NominalKind::ValueClass
            || typed.copyability(map.value_type()) != Copyability::MoveOnly
        {
            return None;
        }
        let classifier = names.index().declarations().get(declaration.index())?;
        if classifier.source_unit() != unit_source {
            return None;
        }
        let Item::Classifier(classifier) = ast.items().get(classifier.root()).ok()?.payload()
        else {
            return None;
        };
        let mut receipt = None;
        let mut captured_print = false;
        for statement in elements {
            let Statement::Expression { expression } =
                ast.statements().get(*statement).ok()?.payload()
            else {
                return None;
            };
            let call = qualify(*expression);
            let row = typed.call(call)?;
            let [parameter] = row.arguments() else {
                return None;
            };
            let call_node = node(call)?;
            let Expression::Call { arguments, .. } = call_node.payload() else {
                return None;
            };
            let [argument] = arguments.as_slice() else {
                return None;
            };
            let operand = qualify(argument.value);
            let operand_node = node(operand)?;
            if argument.named_prefix.is_some()
                || argument.mode_marker.is_some()
                || !row.prints_line()
                || row.aborts()
                || row.receiver().is_some()
                || !matches!(row.target(), UnitCallTarget::External(_))
                || row.return_type() != unit
                || row.result_source() != CallableResultSource::Owned
                || parameter.argument_index() != 0
                || parameter.parameter_index() != 0
                || parameter.mode() != ParameterMode::Borrow
                || parameter.parameter_type() != string
                || !owned.call_argument_completed(operand)
                || !owned.call_site_was_entered(call)
                || owned.call_may_dispatch(call) != Some(true)
            {
                return None;
            }
            if matches!(operand_node.payload(), Expression::Name) {
                if captured_print
                    || captured.is_none()
                    || reference(operand_node.span()) != captured
                {
                    return None;
                }
                captured_print = true;
                continue;
            }
            let projection = index.r06_projection(typed, operand)?;
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                return None;
            };
            let receiver_node = node(receiver)?;
            if receipt.is_some()
                || projection.kind() != UnitAggregateProjectionKind::Field
                || projection.ty() != string
                || typed.expression_type(operand) != Some(string)
                || typed.expression_category(operand) != Some(ExpressionCategory::Place)
                || index
                    .fresh_non_null_use(receiver, typed.non_null_uses())
                    .is_some()
                || index
                    .fresh_non_null_use(operand, typed.non_null_uses())
                    .is_some()
                || typed.expression_type(receiver) != Some(map.value_type())
                || !matches!(receiver_node.payload(), Expression::Name)
                || reference(receiver_node.span()) != Some(*formal)
                || !matches!(operand_node.payload(), Expression::Member { receiver: actual, safe: false, .. } if *actual == receiver.expression())
            {
                return None;
            }
            let field = nominal
                .fields()
                .iter()
                .find(|field| field.symbol() == projection.field() && field.ty() == string)?;
            if !classifier
                .primary_constructor
                .as_ref()
                .is_some_and(|primary| {
                    primary.fields.iter().any(|candidate| {
                        candidate.kind == VariableKind::Val
                            && candidate.name == NameMarker::Present(field.span())
                    })
                })
            {
                return None;
            }
            let loan = index.exact_call_loan(call, operand, owned.loans())?;
            let ends = owned.direct_call_loan_ends();
            let [ordinal] = index.direct_call_end_rows_for_call(call, ends) else {
                return None;
            };
            let end = ends.get(*ordinal)?;
            if loan.kind() != LoanKind::Shared
                || index.call_loan_count(call, owned.loans()) != 1
                || loan.begin_span() != operand_node.span()
                || loan.end_span() != call_node.span()
                || !matches!(loan.target(), UnitLoanTarget::Place(place)
                    if place.root() == *formal && place.as_field_path() == Some(&[field.symbol()][..]))
                || end.loan() != loan
                || end.point() != UnitDropPoint::CallReturn(call)
                || end.preceding_drops() != 0
                || end.preceding_call_loan_ends() != 0
            {
                return None;
            }
            receipt = Some(Self {
                call,
                operand,
                receiver,
                formal: *formal,
                field: field.symbol(),
                owner: map.value_type(),
                target: string,
                begin: operand_node.span(),
            });
        }
        if captured_print != captured.is_some() {
            return None;
        }
        receipt
    }
}
