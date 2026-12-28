//! Approved CB-01/02 source-only candidate recognition, not a cleanup receipt.
//! Nomination alone never grants cleanup, callable or lowering authority.
use super::{Checker, Identity};
use crate::{
    ast::{ItemId, StatementId},
    name_resolution::{DeclarationId, SymbolKind, UnitSymbolId},
    ownership_checking::{ClosureCaptureEffect, OwnershipBindingKind},
    parser::{
        Expression, FunctionBody, FunctionForm, IntegerLiteralKind, Item, LiteralKind, NameMarker,
        PrefixOperator, Statement, StringPart, VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, IntrinsicTypeConstructor, ParameterMode,
        UnitCallableTarget, UnitExpressionId, UnitStatementId, UnitTypeKind,
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Candidate {
    pub(in crate::ownership_checking::compilation_unit) caller: DeclarationId,
    pub(in crate::ownership_checking::compilation_unit) scope: UnitStatementId,
    pub(in crate::ownership_checking::compilation_unit) selector: (UnitExpressionId, UnitSymbolId),
    pub(in crate::ownership_checking::compilation_unit) split:
        (UnitStatementId, UnitExpressionId, UnitSymbolId),
    /// Real true/false order, not declaration order or a fabricated joined origin.
    pub(in crate::ownership_checking::compilation_unit) holders: [Holder; 2],
    pub(in crate::ownership_checking::compilation_unit) receiver: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) sites: [Site; 3],
    /// Actual then/else Name operands; selected holder order follows these.
    pub(in crate::ownership_checking::compilation_unit) arm_reads: [UnitExpressionId; 2],
    pub(in crate::ownership_checking::compilation_unit) prelude: [UnitStatementId; 2],
    /// Original formal/tail order is independent of then/else holder order.
    pub(in crate::ownership_checking::compilation_unit) roots: [RootTail; 2],
    #[cfg(test)]
    pub(in crate::ownership_checking::compilation_unit) root_reads: [UnitExpressionId; 2],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct RootTail {
    pub(in crate::ownership_checking::compilation_unit) root: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) statement: UnitStatementId,
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) read: UnitExpressionId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Holder {
    pub(in crate::ownership_checking::compilation_unit) declaration: UnitStatementId,
    pub(in crate::ownership_checking::compilation_unit) symbol: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) capture: Identity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Site {
    pub(in crate::ownership_checking::compilation_unit) declaration: UnitStatementId,
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) receiver: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) key: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) action: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) result: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) guard:
        (UnitStatementId, UnitExpressionId, bool),
    pub(in crate::ownership_checking::compilation_unit) print: UnitExpressionId,
}

impl Checker<'_> {
    /// Nominate exactly the approved source shape from its typed, source-qualified
    /// identities. No owner/loan state is observed or inferred here; the actual
    /// branch and call retirement proof must separately follow real traversal.
    #[cfg(test)]
    pub(in crate::ownership_checking::compilation_unit) fn retained_map_source_candidate(
        &self,
        caller: DeclarationId,
    ) -> Option<Candidate> {
        let declaration = self.names.index().declarations().get(caller.index())?;
        self.parsed
            .roots()
            .contains(&declaration.root())
            .then_some(())?;
        self.retained_map_source_root(caller, declaration.root())
    }

    /// The planner supplies the actual root, indexed once from parsed roots.
    pub(in crate::ownership_checking::compilation_unit) fn retained_map_source_root(
        &self,
        caller: DeclarationId,
        root: ItemId,
    ) -> Option<Candidate> {
        let ast = self.parsed.ast();
        let declaration = self.names.index().declarations().get(caller.index())?;
        if declaration.id() != caller
            || self
                .names
                .index()
                .source_units()
                .get(self.source_unit.index())?
                .source_id()
                != self.parsed.source_id()
            || declaration.source_unit() != self.source_unit
            || declaration.kind() != SymbolKind::Function
            || declaration.root() != root
        {
            return None;
        }
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(scope),
                    ..
                },
            ..
        } = ast.items().get(declaration.root()).ok()?.payload()
        else {
            return None;
        };
        let Statement::Block { elements } = ast.statements().get(*scope).ok()?.payload() else {
            return None;
        };
        let [
            left_holder,
            right_holder,
            split_statement,
            call0,
            guard0,
            call1,
            guard1,
            call2,
            guard2,
            read0,
            read1,
        ] = elements.as_slice()
        else {
            return None;
        };
        let signature = self.typed.signatures().declaration(caller)?;
        let sig = signature.callable()?;
        if signature.declaration() != caller
            || self.names.declaration_symbol(caller) != Some(signature.symbol())
            || signature.symbol().source_unit() != self.source_unit
            || sig.target() != UnitCallableTarget::Declaration(caller)
            || sig.name_span() != declaration.name_span()
            || sig.extension_receiver_symbol().is_some()
        {
            return None;
        }
        let [table, left, right, flag] = sig.parameters() else {
            return None;
        };
        let types = self.typed.types();
        let int = types.builtin(BuiltinType::Int)?;
        let string = types.builtin(BuiltinType::String)?;
        let boolean = types.builtin(BuiltinType::Boolean)?;
        let unit = types.builtin(BuiltinType::Unit)?;
        if !sig.has_body()
            || sig.receiver().is_some()
            || !sig.type_parameters().is_empty()
            || sig.return_type() != unit
            || sig.result_source() != CallableResultSource::Owned
            || table.mode() != ParameterMode::Borrow
            || flag.mode() != ParameterMode::Borrow
            || left.mode() != ParameterMode::Value
            || right.mode() != ParameterMode::Value
            || left.ty() != string
            || right.ty() != string
            || flag.ty() != boolean
            || !matches!(types.get(table.ty()), Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Map, arguments
            }) if arguments.as_slice() == [int, string])
        {
            return None;
        }
        let [table, left, right, flag] = [
            table.symbol()?,
            left.symbol()?,
            right.symbol()?,
            flag.symbol()?,
        ];
        let parameters = [
            (table, OwnershipBindingKind::Shared),
            (left, OwnershipBindingKind::Owned),
            (right, OwnershipBindingKind::Owned),
            (flag, OwnershipBindingKind::Shared),
        ];
        if parameters
            .iter()
            .enumerate()
            .any(|(i, (symbol, expected))| {
                symbol.source_unit() != self.source_unit
                    || self.symbol_kind(*symbol) != Some(SymbolKind::ValueParameter)
                    || self
                        .bindings
                        .get(symbol)
                        .is_none_or(|binding| binding.kind() != *expected)
                    || parameters[..i]
                        .iter()
                        .any(|(previous, _)| previous == symbol)
            })
        {
            return None;
        }

        let id = |expression| self.unit_expression(expression);
        let stmt = |statement| UnitStatementId::new(self.source_unit, statement);
        let expr = |expression| {
            ast.expressions()
                .get(expression)
                .ok()
                .map(|row| row.payload())
        };
        let name = |expression| {
            let row = ast.expressions().get(expression).ok()?;
            matches!(row.payload(), Expression::Name).then_some(())?;
            self.reference_symbol(row.span())
                .filter(|s| s.source_unit() == self.source_unit)
        };
        let local = |statement| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(statement).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let symbol = *self.marker_symbol(*name)?;
            if symbol.source_unit() != self.source_unit
                || self.symbol_kind(symbol) != Some(SymbolKind::Variable)
            {
                return None;
            }
            Some((symbol, *initializer))
        };
        let statement_expression = |statement| {
            let Statement::Expression { expression } =
                ast.statements().get(statement).ok()?.payload()
            else {
                return None;
            };
            Some(*expression)
        };
        let branch_expression = |branch| {
            let node = ast.statements().get(branch).ok()?;
            if let Statement::ControlBody { elements } = node.payload() {
                let [only] = elements.as_slice() else {
                    return None;
                };
                statement_expression(*only)
            } else {
                statement_expression(branch)
            }
        };
        let callback_type = |ty| {
            matches!(types.get(ty), Some(UnitTypeKind::Function {
            move_only: false, parameters, return_type
        }) if *return_type == unit && matches!(parameters.as_slice(), [arg]
            if arg.mode() == ParameterMode::Borrow && arg.ty() == string))
        };
        let print = |call| {
            let Expression::Call { arguments, .. } = expr(call)? else {
                return None;
            };
            let [arg] = arguments.as_slice() else {
                return None;
            };
            let desc = self.typed.call(id(call))?;
            let [parameter] = desc.arguments() else {
                return None;
            };
            (desc.expression() == id(call)
                && desc.prints_line()
                && !desc.aborts()
                && desc.receiver().is_none()
                && desc.result_source() == CallableResultSource::Owned
                && desc.return_type() == unit
                && self.typed.expression_falls_through(id(call)) == Some(true)
                && parameter.argument_index() == 0
                && parameter.parameter_index() == 0
                && parameter.mode() == ParameterMode::Borrow
                && parameter.parameter_type() == string
                && !parameter.crosses_thread()
                && arg.named_prefix.is_none()
                && arg.mode_marker.is_none()
                && self.typed.expression_type(id(arg.value)) == Some(string))
            .then_some(arg.value)
        };
        let holder = |statement: StatementId, root: UnitSymbolId| {
            let (symbol, formation) = local(statement)?;
            let Expression::Lambda {
                move_span: None,
                parameters,
                arrow_span: Some(_),
                body,
                ..
            } = expr(formation)?
            else {
                return None;
            };
            let [marker] = parameters.as_slice() else {
                return None;
            };
            let parameter = *self.marker_symbol(NameMarker::Present(*marker))?;
            if parameter.source_unit() != self.source_unit
                || self.symbol_kind(parameter) != Some(SymbolKind::LambdaParameter)
                || self.typed.symbol_type(parameter) != Some(string)
                || !callback_type(self.typed.symbol_type(symbol)?)
                || self.typed.symbol_type(symbol) != self.typed.expression_type(id(formation))
                || !self.is_move_only_variable(symbol)
            {
                return None;
            }
            // Exactly the original read-only print composition, no extra lambda effects.
            let Statement::LambdaBody { elements } = ast.statements().get(*body).ok()?.payload()
            else {
                return None;
            };
            let [first, second] = elements.as_slice() else {
                return None;
            };
            if name(print(statement_expression(*first)?)?)? != root
                || name(print(statement_expression(*second)?)?)? != parameter
            {
                return None;
            }
            let capture = self.conditional_capture_identity(formation)?;
            if capture.source != root
                || capture.formation != id(formation)
                || self.captures_of(formation).next()?.effect() != ClosureCaptureEffect::Borrow
            {
                return None;
            }
            Some(Holder {
                declaration: stmt(statement),
                symbol,
                capture,
            })
        };
        let first = holder(*left_holder, left)?;
        let second = holder(*right_holder, right)?;
        if first.symbol == second.symbol || first.capture.formation == second.capture.formation {
            return None;
        }
        let (selected, split) = local(*split_statement)?;
        if selected == first.symbol
            || selected == second.symbol
            || !self.is_move_only_variable(selected)
            || self.typed.symbol_type(selected) != self.typed.expression_type(id(split))
            || self.typed.expression_falls_through(id(split)) != Some(true)
        {
            return None;
        }
        let selected_type = self.typed.symbol_type(selected)?;
        if !callback_type(selected_type)
            || self.typed.symbol_type(first.symbol) != Some(selected_type)
            || self.typed.symbol_type(second.symbol) != Some(selected_type)
        {
            return None;
        }
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = expr(split)?
        else {
            return None;
        };
        if name(*condition)? != flag || self.typed.expression_type(id(*condition)) != Some(boolean)
        {
            return None;
        }
        let arm_reads = [branch_expression(*then_branch)?, branch_expression(*other)?];
        let arms = [name(arm_reads[0])?, name(arm_reads[1])?];
        let prelude = [first.declaration, second.declaration];
        let holders = if arms == [first.symbol, second.symbol] {
            [first, second]
        } else if arms == [second.symbol, first.symbol] {
            [second, first]
        } else {
            return None;
        };
        let site = |declaration, guard, negated| {
            let (result, call) = local(declaration)?;
            let Expression::Call {
                callee, arguments, ..
            } = expr(call)?
            else {
                return None;
            };
            let Expression::Member {
                receiver,
                safe: false,
                ..
            } = expr(*callee)?
            else {
                return None;
            };
            let [key, action] = arguments.as_slice() else {
                return None;
            };
            if arguments
                .iter()
                .any(|arg| arg.named_prefix.is_some() || arg.mode_marker.is_some())
                || name(*receiver)? != table
                || name(action.value)? != selected
                || !matches!(
                    expr(key.value)?,
                    Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                )
                || self.typed.expression_type(id(key.value)) != Some(int)
                || self.typed.expression_type(id(action.value)) != Some(selected_type)
                || self.typed.expression_type(id(call)) != Some(boolean)
                || self.typed.expression_falls_through(id(call)) != Some(true)
                || self.typed.symbol_type(result) != Some(boolean)
            {
                return None;
            }
            let map = self.typed.map_with_value(id(call))?;
            if map.expression() != id(call)
                || map.receiver() != id(*receiver)
                || map.key() != id(key.value)
                || map.action() != id(action.value)
                || map.key_type() != int
                || map.value_type() != string
                || map.action_type() != selected_type
            {
                return None;
            }
            let decision = statement_expression(guard)?;
            let Expression::If {
                condition,
                then_branch,
                else_branch: None,
                ..
            } = expr(decision)?
            else {
                return None;
            };
            let operand = if negated {
                let Expression::Prefix {
                    operator: PrefixOperator::Not,
                    operand,
                    ..
                } = expr(*condition)?
                else {
                    return None;
                };
                *operand
            } else {
                *condition
            };
            if name(operand)? != result
                || self.typed.expression_type(id(*condition)) != Some(boolean)
            {
                return None;
            }
            let output = branch_expression(*then_branch)?;
            let Expression::String { parts } = expr(print(output)?)? else {
                return None;
            };
            if parts
                .iter()
                .any(|part| !matches!(part, StringPart::Text(_)))
            {
                return None;
            }
            Some(Site {
                declaration: stmt(declaration),
                call: id(call),
                receiver: map.receiver(),
                key: map.key(),
                action: map.action(),
                result,
                guard: (stmt(guard), id(*condition), negated),
                print: id(output),
            })
        };
        let sites = [
            site(*call0, *guard0, false)?,
            site(*call1, *guard1, true)?,
            site(*call2, *guard2, false)?,
        ];
        if sites.iter().enumerate().any(|(i, site)| {
            sites[..i].iter().any(|old| {
                old.call == site.call
                    || old.result == site.result
                    || old.action == site.action
                    || old.key == site.key
            })
        }) {
            return None;
        }
        let tail = |statement, root| {
            let call = statement_expression(statement)?;
            let read = print(call)?;
            (name(read)? == root).then(|| RootTail {
                root,
                statement: stmt(statement),
                call: id(call),
                read: id(read),
            })
        };
        let roots = [tail(*read0, left)?, tail(*read1, right)?];
        #[cfg(test)]
        let root_reads = roots.each_ref().map(|tail| tail.read);
        Some(Candidate {
            caller,
            scope: stmt(*scope),
            selector: (id(*condition), flag),
            split: (stmt(*split_statement), id(split), selected),
            holders,
            receiver: table,
            sites,
            arm_reads: arm_reads.map(id),
            prelude,
            roots,
            #[cfg(test)]
            root_reads,
        })
    }
}
