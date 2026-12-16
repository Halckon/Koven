mod heap_fields;
mod scalar;

use std::fmt::{self, Write};

use super::model::{
    BinaryOperator, CallableSignature, CheckedArithmeticOperator, ClosureCaptureOperand,
    ComparisonOperator, Edge, EntityId, EntityType, FileCall, Function, IntegerBitwiseOperator,
    LoanKind, Module, NetCall, Operation, Origin, PlaceAccess, Program, SsaTypeId, TerminatorKind,
};

use super::verify_types::render_types::{map, write_type_kind};
use scalar::{write_constant, write_float_arithmetic};

const fn binary_name(operator: BinaryOperator) -> &'static str {
    match operator {
        BinaryOperator::Add => "add",
        BinaryOperator::Subtract => "sub",
        BinaryOperator::Multiply => "mul",
        BinaryOperator::Equal => "eq",
        BinaryOperator::LessThan => "lt",
    }
}

const fn integer_bitwise_name(operator: IntegerBitwiseOperator) -> &'static str {
    match operator {
        IntegerBitwiseOperator::And => "and",
        IntegerBitwiseOperator::Or => "or",
        IntegerBitwiseOperator::Xor => "xor",
        IntegerBitwiseOperator::Shl => "shl",
        IntegerBitwiseOperator::Shr => "shr",
        IntegerBitwiseOperator::Ushr => "ushr",
    }
}

const fn checked_arithmetic_name(operator: CheckedArithmeticOperator) -> &'static str {
    match operator {
        CheckedArithmeticOperator::Add => "add",
        CheckedArithmeticOperator::Subtract => "sub",
        CheckedArithmeticOperator::Multiply => "mul",
        CheckedArithmeticOperator::Divide => "div",
        CheckedArithmeticOperator::Remainder => "rem",
        CheckedArithmeticOperator::RemainderOrNull => "rem.or_null",
    }
}

const fn comparison_name(operator: ComparisonOperator) -> &'static str {
    match operator {
        ComparisonOperator::Equal => "eq",
        ComparisonOperator::NotEqual => "ne",
        ComparisonOperator::LessThan => "lt",
        ComparisonOperator::LessThanOrEqual => "le",
        ComparisonOperator::GreaterThan => "gt",
        ComparisonOperator::GreaterThanOrEqual => "ge",
    }
}

/// 生成只用于调试和测试的确定性 SSA 文本。
pub(super) fn render_program(program: &Program) -> String {
    let mut output = String::new();
    // Writing into a String is infallible; fmt::Result only keeps the helpers composable.
    write_program(&mut output, program).expect("writing SSA debug text into a String cannot fail");
    output
}

fn write_program(output: &mut String, program: &Program) -> fmt::Result {
    for (index, module) in program.modules.iter().enumerate() {
        if index != 0 {
            output.push('\n');
        }
        write_module(output, module)?;
    }
    Ok(())
}

fn write_module(output: &mut String, module: &Module) -> fmt::Result {
    writeln!(output, "module {:?} {{", module.name)?;
    for (index, kind) in module.types.iter().enumerate() {
        write!(output, "  !t{index} = ")?;
        write_type_kind(output, kind)?;
        writeln!(output)?;
    }
    for (owner, function) in &module.deinits {
        writeln!(
            output,
            "  deinit !t{} = @f{}",
            owner.index(),
            function.index()
        )?;
    }
    if !module.types.is_empty() && !module.functions.is_empty() {
        writeln!(output)?;
    }
    for (index, function) in module.functions.iter().enumerate() {
        if index != 0 {
            writeln!(output)?;
        }
        write_function(output, function)?;
    }
    writeln!(output, "}}")
}

pub(in crate::ssa) fn write_callable_signature(
    output: &mut String,
    signature: &CallableSignature,
) -> fmt::Result {
    output.push('(');
    for (index, parameter) in signature.parameters.iter().enumerate() {
        if index != 0 {
            output.write_str(", ")?;
        }
        write_entity_type(output, *parameter)?;
    }
    if signature.never_returns {
        return output.write_str(") -> never");
    }
    output.write_str(") -> (")?;
    write_type_ids(output, &signature.returns)?;
    output.push(')');
    Ok(())
}

fn write_function(output: &mut String, function: &Function) -> fmt::Result {
    write!(output, "  func {:?}(", function.name)?;
    if let Some(entry) = function.blocks.first() {
        if function.receiver.is_some() {
            if let Some((receiver, parameters)) = entry.parameters.split_first() {
                output.write_str("receiver ")?;
                write_entities_with_types(output, function, std::slice::from_ref(receiver))?;
                if !parameters.is_empty() {
                    output.write_str("; ")?;
                    write_entities_with_types(output, function, parameters)?;
                }
            } else {
                output.write_str("receiver <missing>")?;
            }
        } else {
            write_entities_with_types(output, function, &entry.parameters)?;
        }
    }
    output.write_str(") -> (")?;
    if let Some(index) = function.borrow_return {
        write!(output, "borrow from parameter[{index}] ")?;
    }
    write_type_ids(output, &function.return_types)?;
    output.write_str(") ")?;
    if function.never_returns {
        output.write_str("noreturn ")?;
    }
    write_origin(output, &function.origin)?;
    writeln!(output, " {{")?;

    for block in &function.blocks {
        write!(output, "    bb{}(", block.id.index())?;
        write_entities_with_types(output, function, &block.parameters)?;
        output.write_str(") ")?;
        write_origin(output, &block.origin)?;
        writeln!(output, ":")?;

        for instruction_id in &block.instructions {
            let Some(instruction) = function.instruction(*instruction_id) else {
                writeln!(
                    output,
                    "      i{}: <unknown instruction>",
                    instruction_id.index()
                )?;
                continue;
            };
            write!(output, "      i{}: ", instruction.id.index())?;
            if !instruction.results.is_empty() {
                write_entity_ids(output, &instruction.results)?;
                output.write_str(" = ")?;
            }
            write_operation(output, &instruction.operation)?;
            if !instruction.results.is_empty() {
                output.write_str(" : ")?;
                write_entity_types(output, function, &instruction.results)?;
            }
            output.push(' ');
            write_origin(output, &instruction.origin)?;
            writeln!(output)?;
        }

        write!(output, "      ")?;
        match &block.terminator {
            Some(terminator) => {
                write_terminator(output, &terminator.kind)?;
                output.push(' ');
                write_origin(output, &terminator.origin)?;
            }
            None => output.write_str("<missing terminator>")?,
        }
        writeln!(output)?;
    }
    writeln!(output, "  }}")
}

fn write_entities_with_types(
    output: &mut String,
    function: &Function,
    entities: &[EntityId],
) -> fmt::Result {
    for (index, entity) in entities.iter().enumerate() {
        if index != 0 {
            output.write_str(", ")?;
        }
        write_entity_id(output, *entity)?;
        output.write_str(": ")?;
        match function.entity(*entity) {
            Some(data) => write_entity_type(output, data.ty)?,
            None => output.write_str("<unknown>")?,
        }
    }
    Ok(())
}

fn write_entity_types(
    output: &mut String,
    function: &Function,
    entities: &[EntityId],
) -> fmt::Result {
    output.push('(');
    for (index, entity) in entities.iter().enumerate() {
        if index != 0 {
            output.write_str(", ")?;
        }
        match function.entity(*entity) {
            Some(data) => write_entity_type(output, data.ty)?,
            None => output.write_str("<unknown>")?,
        }
    }
    output.push(')');
    Ok(())
}

fn write_entity_ids(output: &mut String, entities: &[EntityId]) -> fmt::Result {
    for (index, entity) in entities.iter().enumerate() {
        if index != 0 {
            output.write_str(", ")?;
        }
        write_entity_id(output, *entity)?;
    }
    Ok(())
}

pub(in crate::ssa) fn write_entity_id(output: &mut String, entity: EntityId) -> fmt::Result {
    match entity {
        EntityId::Value(id) => write!(output, "%v{}", id.index()),
        EntityId::Place(id) => write!(output, "%p{}", id.index()),
        EntityId::Loan(id) => write!(output, "%l{}", id.index()),
    }
}

fn write_entity_type(output: &mut String, ty: EntityType) -> fmt::Result {
    match ty {
        EntityType::Value(ty) => {
            output.write_str("value ")?;
            write_type_id(output, ty)
        }
        EntityType::Place(ty) => {
            output.write_str("place ")?;
            write_type_id(output, ty)
        }
        EntityType::Loan { kind, target } => {
            write!(
                output,
                "loan.{} ",
                match kind {
                    LoanKind::Shared => "shared",
                    LoanKind::Exclusive => "exclusive",
                }
            )?;
            write_type_id(output, target)
        }
    }
}

pub(in crate::ssa) fn write_type_ids(output: &mut String, types: &[SsaTypeId]) -> fmt::Result {
    for (index, ty) in types.iter().enumerate() {
        if index != 0 {
            output.write_str(", ")?;
        }
        write_type_id(output, *ty)?;
    }
    Ok(())
}

pub(in crate::ssa) fn write_type_id(output: &mut String, ty: SsaTypeId) -> fmt::Result {
    write!(output, "!t{}", ty.index())
}

fn write_operation(output: &mut String, operation: &Operation) -> fmt::Result {
    match operation {
        Operation::Constant(constant) => {
            output.write_str("const ")?;
            write_constant(output, constant)
        }
        Operation::PrintLiteral { bytes } => write!(output, "print.literal {bytes:?}"),
        Operation::StringLiteral { string, bytes } => {
            output.write_str("string.literal ")?;
            write_type_id(output, *string)?;
            write!(output, ", {bytes:?}")
        }
        Operation::StringAppend { owner, fragment } => {
            output.write_str("string.append ")?;
            write_entity_id(output, EntityId::Value(*owner))?;
            output.write_str(", ")?;
            write_entity_id(output, *fragment)
        }
        Operation::StringConcat { left, right } => {
            output.write_str("string.concat ")?;
            write_entity_id(output, *left)?;
            output.write_str(", ")?;
            write_entity_id(output, *right)
        }
        Operation::StringFromScalar { scalar } => {
            output.write_str("string.from_scalar ")?;
            write_entity_id(output, EntityId::Value(*scalar))
        }
        Operation::StringClone { source } => {
            output.write_str("string.clone ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::StringByteLength { source } => {
            output.write_str("string.byte_length ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::StdoutWrite { source } => {
            output.write_str("stdout.write ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::StderrWrite { source } => {
            output.write_str("stderr.write ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        // SPEC-0926：实体按 path、bytes、标量顺序渲染。
        Operation::File(call) => {
            output.write_str(match call {
                FileCall::Load { .. } => "file.load ",
                FileCall::LoadedSize { .. } => "file.loaded_size ",
                FileCall::LoadedByte { .. } => "file.loaded_byte ",
                FileCall::Release { .. } => "file.release ",
                FileCall::Write { .. } => "file.write ",
                FileCall::ReadLine { .. } => "file.read_line ",
                FileCall::DirectoryLoad { .. } => "file.directory_load ",
                FileCall::ProcessExit { .. } => "file.process_exit ",
            })?;
            write_entity_ids(output, &operation.entities())
        }
        // SPEC-0927：实体按借用句柄、值操作数顺序渲染。
        Operation::Net(call) => {
            output.write_str(match call {
                NetCall::TcpOpen { .. } => "net.tcp_open ",
                NetCall::Adopt { .. } => "net.adopt ",
                NetCall::LocalAddr { .. } => "net.local_addr ",
                NetCall::Close { .. } => "net.close ",
                NetCall::TcpConnect { .. } => "net.tcp_connect ",
                NetCall::Accept { .. } => "net.accept ",
                NetCall::Read { .. } => "net.read ",
                NetCall::Write { .. } => "net.write ",
                NetCall::ShutdownWrite { .. } => "net.shutdown_write ",
                NetCall::PeerAddr { .. } => "net.peer_addr ",
            })?;
            write_entity_ids(output, &operation.entities())
        }
        Operation::StringByteAt { source, index } => {
            output.write_str("string.byte_at ")?;
            write_entity_id(output, EntityId::Loan(*source))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*index))
        }
        Operation::Utf8ErrorOffset { source } => {
            output.write_str("utf8.error_offset ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::StringCopyBytes { source } => {
            output.write_str("string.copy_bytes ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::StringCopySlice { source, start, end } => {
            output.write_str("string.copy_slice ")?;
            write_entity_id(output, EntityId::Loan(*source))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*start))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*end))
        }
        Operation::StringEqual { left, right } => {
            output.write_str("string.equal ")?;
            write_entity_id(output, *left)?;
            output.write_str(", ")?;
            write_entity_id(output, *right)
        }
        Operation::StringCompare {
            operator,
            left,
            right,
        } => {
            write!(output, "string.cmp.{} ", comparison_name(*operator))?;
            write_entity_id(output, *left)?;
            output.write_str(", ")?;
            write_entity_id(output, *right)
        }
        Operation::PrintString { value } => {
            output.write_str("print.string ")?;
            write_entity_id(output, EntityId::Loan(*value))
        }
        Operation::Binary {
            operator,
            left,
            right,
        } => {
            write!(output, "{} ", binary_name(*operator))?;
            write_entity_id(output, EntityId::Value(*left))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*right))
        }
        Operation::FloatArithmetic {
            operator,
            left,
            right,
        } => write_float_arithmetic(output, *operator, *left, *right),
        Operation::CheckedArithmetic {
            operator,
            left,
            right,
        } => {
            write!(output, "checked.{} ", checked_arithmetic_name(*operator))?;
            write_entity_id(output, EntityId::Value(*left))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*right))
        }
        Operation::IntegerBitwise {
            operator,
            left,
            right,
        } => {
            write!(output, "bitwise.{} ", integer_bitwise_name(*operator))?;
            write_entity_id(output, EntityId::Value(*left))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*right))
        }
        Operation::IntegerRangeConstruct {
            first,
            bound,
            inclusive,
        } => {
            write!(
                output,
                "integer.range.{} ",
                if *inclusive { "inclusive" } else { "exclusive" }
            )?;
            write_entity_id(output, EntityId::Value(*first))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*bound))
        }
        Operation::IntegerRangeContains { value, range } => {
            output.write_str("integer.range.contains ")?;
            write_entity_id(output, EntityId::Value(*value))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*range))
        }
        Operation::IntegerRangeEqual { left, right } => {
            output.write_str("integer.range.equal ")?;
            write_entity_id(output, EntityId::Value(*left))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*right))
        }
        Operation::CheckedIntegerConvert { operand } => {
            output.write_str("checked.convert ")?;
            write_entity_id(output, EntityId::Value(*operand))
        }
        Operation::IntegerNot { operand } => {
            output.write_str("bitwise.inv ")?;
            write_entity_id(output, EntityId::Value(*operand))
        }
        Operation::Compare {
            operator,
            left,
            right,
        } => {
            write!(output, "cmp.{} ", comparison_name(*operator))?;
            write_entity_id(output, EntityId::Value(*left))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*right))
        }
        Operation::BooleanNot { operand } => {
            output.write_str("not ")?;
            write_entity_id(output, EntityId::Value(*operand))
        }
        Operation::DirectCall {
            callee,
            receiver,
            arguments,
        } => {
            write!(output, "call @f{}(", callee.index())?;
            if let Some(receiver) = receiver {
                output.write_str("receiver ")?;
                write_entity_id(output, *receiver)?;
                if !arguments.is_empty() {
                    output.write_str("; ")?;
                }
            }
            write_entity_ids(output, arguments)?;
            output.push(')');
            Ok(())
        }
        Operation::FunctionAddress { target } => {
            write!(output, "function_address @f{}", target.index())
        }
        Operation::BorrowCall {
            callee,
            arguments,
            source,
        } => {
            write!(output, "borrow.call @f{} from ", callee.index())?;
            write_entity_id(output, EntityId::Loan(*source))?;
            output.push('(');
            write_entity_ids(output, arguments)?;
            output.push(')');
            Ok(())
        }
        Operation::RangeConstruct {
            view,
            source,
            begin,
            end,
        } => write!(
            output,
            "range.construct !t{} from {source:?} [{begin:?}, {end:?})",
            view.index()
        ),
        Operation::RangeCall {
            callee,
            arguments,
            source,
        } => write!(
            output,
            "range.call @f{} {arguments:?} from {source:?}",
            callee.index()
        ),
        Operation::RangeLength { view } => write!(output, "range.length {view:?}"),
        Operation::RangeElementPlace { view, index } => {
            write!(output, "range.element.place {view:?} {index:?}")
        }
        Operation::RangeEnd { view, source } => write!(output, "range.end {view:?} {source:?}"),
        Operation::ClosureConstruct {
            closure,
            thunk,
            captures,
        } => {
            output.write_str("closure.construct ")?;
            write_type_id(output, *closure)?;
            write!(output, ", @f{}(", thunk.index())?;
            for (index, capture) in captures.iter().enumerate() {
                if index != 0 {
                    output.write_str(", ")?;
                }
                match capture {
                    ClosureCaptureOperand::Shared(loan) => {
                        output.write_str("shared ")?;
                        write_entity_id(output, EntityId::Loan(*loan))?;
                    }
                    ClosureCaptureOperand::Owned(value) => {
                        output.write_str("owned ")?;
                        write_entity_id(output, EntityId::Value(*value))?;
                    }
                }
            }
            output.push(')');
            Ok(())
        }
        Operation::CallableInvoke {
            callable,
            arguments,
        } => {
            output.write_str("invoke ")?;
            write_entity_id(output, EntityId::Value(*callable))?;
            output.push('(');
            write_entity_ids(output, arguments)?;
            output.push(')');
            Ok(())
        }
        #[cfg(test)]
        Operation::PackScopedOwningCallable { payload } => {
            output.write_str("experimental.pack.scoped-owning-callable ")?;
            write_entity_id(output, EntityId::Value(*payload))
        }
        #[cfg(test)]
        Operation::WrapScopedOwningCallable { body } => {
            use crate::ssa::model::ScopedOwningBody;
            match body {
                ScopedOwningBody::Empty { callable } => {
                    output.write_str("wrap.scoped-owning-callable.empty ")?;
                    write_entity_id(output, EntityId::Value(*callable))
                }
                ScopedOwningBody::Capture { inner } => {
                    output.write_str("wrap.scoped-owning-callable.capture ")?;
                    write_entity_id(output, EntityId::Value(*inner))
                }
            }
        }
        Operation::CallableViewOf { source } => {
            output.write_str("callable.view ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::CallableInvokeView { view, arguments } => {
            output.write_str("invoke.view ")?;
            write_entity_id(output, EntityId::Loan(*view))?;
            output.push('(');
            write_entity_ids(output, arguments)?;
            output.push(')');
            Ok(())
        }
        Operation::AggregateConstruct { aggregate, fields } => {
            output.write_str("aggregate.construct ")?;
            write_type_id(output, *aggregate)?;
            output.push('(');
            let fields = fields
                .iter()
                .copied()
                .map(EntityId::Value)
                .collect::<Vec<_>>();
            write_entity_ids(output, &fields)?;
            output.push(')');
            Ok(())
        }
        Operation::AggregateProject { aggregate, field } => {
            output.write_str("aggregate.project ")?;
            write_entity_id(output, EntityId::Value(*aggregate))?;
            write!(output, ", {field}")
        }
        Operation::AggregateExplode { aggregate } => {
            output.write_str("aggregate.explode ")?;
            write_entity_id(output, EntityId::Value(*aggregate))
        }
        Operation::AggregateCopyExplode { aggregate } => {
            output.write_str("aggregate.copy_explode ")?;
            write_entity_id(output, EntityId::Value(*aggregate))
        }
        Operation::TaggedConstruct {
            tagged,
            variant,
            payload,
        } => {
            output.write_str("tagged.construct ")?;
            write_type_id(output, *tagged)?;
            write!(output, ", {variant}, ")?;
            write_entity_id(output, EntityId::Value(*payload))
        }
        Operation::TaggedPayloadPlace { owner, variant } => {
            output.write_str("tagged.payload_place ")?;
            write_entity_id(output, EntityId::Value(*owner))?;
            write!(output, ", {variant}")
        }
        Operation::TaggedTake { owner, variant } => {
            output.write_str("tagged.take ")?;
            write_entity_id(output, EntityId::Value(*owner))?;
            write!(output, ", {variant}")
        }
        Operation::TaggedDiscriminant { owner } => {
            output.write_str("tagged.discriminant ")?;
            write_entity_id(output, EntityId::Value(*owner))
        }
        Operation::SharedTaggedPayloadLoan { base, variant } => {
            output.write_str("tagged.shared_payload_loan ")?;
            write_entity_id(output, EntityId::Loan(*base))?;
            write!(output, ", {variant}")
        }
        Operation::BorrowedTaggedDiscriminant { source } => {
            output.write_str("tagged.borrowed_discriminant ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::HeapAllocate { owner, payload } => {
            output.write_str("heap.allocate ")?;
            write_type_id(output, *owner)?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*payload))
        }
        Operation::BoxUnbox { owner } => {
            output.write_str("box.unbox ")?;
            write_entity_id(output, EntityId::Value(*owner))
        }
        Operation::ThreadSpawn { closure } => {
            output.write_str("thread.spawn ")?;
            write_entity_id(output, EntityId::Value(*closure))
        }
        Operation::ThreadJoin { thread } => {
            output.write_str("thread.join ")?;
            write_entity_id(output, EntityId::Value(*thread))
        }
        Operation::ChannelOpen { channel } => write!(output, "channel.open t{}", channel.index()),
        Operation::ChannelSend { sender, value } => {
            output.write_str("channel.send ")?;
            write_entity_id(output, *sender)?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*value))
        }
        Operation::SenderClone { sender } => {
            output.write_str("channel.sender_clone ")?;
            write_entity_id(output, *sender)
        }
        Operation::ChannelReceive { receiver } => {
            output.write_str("channel.receive ")?;
            write_entity_id(output, *receiver)
        }
        Operation::HeapPayloadPlace { owner } => {
            output.write_str("heap.payload_place ")?;
            write_entity_id(output, EntityId::Value(*owner))
        }
        Operation::HeapFieldRead { .. }
        | Operation::HeapFieldReplace { .. }
        | Operation::HeapFieldExchange { .. }
        | Operation::HeapReceiverFieldExchange { .. }
        | Operation::InoutExchange { .. }
        | Operation::ExclusiveRootReborrow { .. } => heap_fields::write(output, operation),
        Operation::InlineFieldReplace {
            receiver,
            field,
            value,
        } => {
            output.write_str("inline.field_replace ")?;
            write_entity_id(output, EntityId::Loan(*receiver))?;
            write!(output, ", {field}, ")?;
            write_entity_id(output, EntityId::Value(*value))
        }
        Operation::SharedAllocate { owner, payload } => {
            output.write_str("shared.allocate ")?;
            write_type_id(output, *owner)?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*payload))
        }
        Operation::SharedRetain { owner } => {
            output.write_str("shared.retain ")?;
            write_entity_id(output, *owner)
        }
        Operation::SharedPayloadPlace { owner } => {
            output.write_str("shared.payload_place ")?;
            write_entity_id(output, *owner)
        }
        Operation::SharedHeapPayloadLoan { source } => {
            output.write_str("heap.payload_loan ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::SharedPayloadLoan { source } => {
            output.write_str("shared.payload_loan ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::NullableWrap { nullable, owner } => {
            output.write_str("nullable.wrap ")?;
            write_type_id(output, *nullable)?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*owner))
        }
        Operation::NullableNull { nullable } => {
            output.write_str("nullable.null ")?;
            write_type_id(output, *nullable)
        }
        Operation::NullableIsNull { owner } => {
            output.write_str("nullable.is_null ")?;
            write_entity_id(output, EntityId::Value(*owner))
        }
        Operation::NullableLoanIsNull { source } => {
            output.write_str("nullable.loan_is_null ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::NullableTake { owner, proof } => {
            output.write_str("nullable.take ")?;
            write_entity_id(output, EntityId::Value(*owner))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Loan(*proof))
        }
        Operation::ContainerConstruct {
            container,
            elements,
        } => {
            output.write_str("container.construct ")?;
            write_type_id(output, *container)?;
            output.push('(');
            let elements = elements
                .iter()
                .copied()
                .map(EntityId::Value)
                .collect::<Vec<_>>();
            write_entity_ids(output, &elements)?;
            output.push(')');
            Ok(())
        }
        Operation::ContainerGenerate {
            container,
            length,
            initializer,
        } => {
            output.write_str("container.generate ")?;
            write_type_id(output, *container)?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*length))?;
            write!(output, ", @f{}", initializer.index())
        }
        Operation::ContainerGenerateBorrowed {
            container,
            length,
            initializer,
        } => {
            output.write_str("container.generate_borrowed ")?;
            write_type_id(output, *container)?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*length))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Loan(*initializer))
        }
        Operation::ContainerLength { owner } => {
            output.write_str("container.length ")?;
            write_entity_id(output, *owner)
        }
        Operation::ProjectedSwap { root, loans } => {
            output.write_str("swap.projected ")?;
            if let Some(root) = root {
                write_entity_id(output, EntityId::Value(*root))?;
                output.write_str(", ")?;
            }
            write_entity_ids(output, &loans.map(EntityId::Loan))
        }
        Operation::ContainerElementPlace { owner, index } => {
            output.write_str("container.element_place ")?;
            write_entity_id(output, *owner)?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*index))
        }
        Operation::ContainerAppend { owner, element } => {
            output.write_str("container.append ")?;
            let operands = [EntityId::Value(*owner), EntityId::Value(*element)];
            write_entity_ids(output, &operands)
        }
        Operation::ContainerAppendInout { loan, element } => {
            output.write_str("container.append_inout ")?;
            let operands = [EntityId::Loan(*loan), EntityId::Value(*element)];
            write_entity_ids(output, &operands)
        }
        Operation::ContainerClear { owner } => {
            output.write_str("container.clear ")?;
            write_entity_id(output, EntityId::Value(*owner))
        }
        Operation::ContainerRemoveAt { owner, index } => {
            output.write_str("container.remove_at ")?;
            write_entity_id(output, EntityId::Value(*owner))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*index))
        }
        Operation::ContainerRemoveFirst { owner } => {
            output.write_str("container.remove_first ")?;
            write_entity_id(output, EntityId::Value(*owner))
        }
        Operation::ContainerRemoveLast { owner } => {
            output.write_str("container.remove_last ")?;
            write_entity_id(output, EntityId::Value(*owner))
        }
        Operation::ContainerInsertAt {
            owner,
            index,
            element,
        } => {
            output.write_str("container.insert_at ")?;
            write_entity_id(output, EntityId::Value(*owner))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*index))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*element))
        }
        Operation::ContainerReplace {
            owner,
            index,
            value,
        } => {
            output.write_str("container.replace ")?;
            write_entity_id(output, EntityId::Value(*owner))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*index))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*value))
        }
        Operation::MapIterationFirst { .. }
        | Operation::MapIterationHasNext { .. }
        | Operation::MapIterationNext { .. }
        | Operation::MapIterationKeyLoan { .. }
        | Operation::MapIterationValueLoan { .. }
        | Operation::MapConstruct { .. }
        | Operation::MapConsume { .. }
        | Operation::MapSize { .. }
        | Operation::MapContains { .. }
        | Operation::MapRequireValue { .. }
        | Operation::MapWithValue { .. }
        | Operation::MapGet { .. }
        | Operation::MapResultUnwrap { .. }
        | Operation::MapPut { .. }
        | Operation::MapRemove { .. } => map::write_operation(output, operation),
        Operation::FieldPlace { base, field } => {
            output.write_str("field_place ")?;
            write_entity_id(output, EntityId::Place(*base))?;
            write!(output, ", {field}")
        }
        Operation::SharedFieldLoan { base, field } => {
            output.write_str("shared_field_loan ")?;
            write_entity_id(output, EntityId::Loan(*base))?;
            write!(output, ", {field}")
        }
        Operation::SharedHeapFieldLoan { .. } | Operation::ExclusiveHeapFieldLoan { .. } => {
            heap_fields::write(output, operation)
        }
        Operation::SharedReborrow { source } => {
            output.write_str("shared_reborrow ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::SharedReferenceFollow { source } => {
            output.write_str("shared_reference.follow ")?;
            write_entity_id(output, EntityId::Loan(*source))
        }
        Operation::Copy { source } => {
            output.write_str("copy ")?;
            write_entity_id(output, EntityId::Value(*source))
        }
        Operation::Consume { owner } => {
            output.write_str("consume ")?;
            write_entity_id(output, EntityId::Value(*owner))
        }
        Operation::RootPlace { owner } => {
            output.write_str("root_place ")?;
            write_entity_id(output, EntityId::Value(*owner))
        }
        Operation::RootPlaceTake { owner, place } => {
            output.write_str("root_place_take ")?;
            write_entity_id(output, EntityId::Value(*owner))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Place(*place))
        }
        Operation::RootReplace {
            owner,
            loan,
            replacement,
        } => {
            output.write_str("root_replace ")?;
            write_entity_id(output, EntityId::Value(*owner))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Loan(*loan))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*replacement))
        }
        Operation::RootSwap { owners, loans } => {
            output.write_str("root_swap ")?;
            for index in 0..2 {
                if index != 0 {
                    output.write_str(", ")?;
                }
                write_entity_id(output, EntityId::Value(owners[index]))?;
                output.write_str(", ")?;
                write_entity_id(output, EntityId::Loan(loans[index]))?;
            }
            Ok(())
        }
        Operation::BorrowBegin { place, kind } => {
            write!(
                output,
                "borrow.{} ",
                match kind {
                    LoanKind::Shared => "shared",
                    LoanKind::Exclusive => "exclusive",
                }
            )?;
            write_entity_id(output, EntityId::Place(*place))
        }
        Operation::BorrowEnd { loan } => {
            output.write_str("end_borrow ")?;
            write_entity_id(output, EntityId::Loan(*loan))
        }
        Operation::Read { source } => {
            output.write_str("read ")?;
            match source {
                PlaceAccess::Place(place) => write_entity_id(output, EntityId::Place(*place)),
                PlaceAccess::Loan(loan) => write_entity_id(output, EntityId::Loan(*loan)),
            }
        }
        Operation::Mutate { place, value } => {
            output.write_str("mutate ")?;
            write_entity_id(output, EntityId::Place(*place))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*value))
        }
        Operation::LoanMutate { loan, value } => {
            output.write_str("mutate ")?;
            write_entity_id(output, EntityId::Loan(*loan))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*value))
        }
        Operation::LoanReplace { loan, value } => {
            output.write_str("loan.replace ")?;
            write_entity_id(output, EntityId::Loan(*loan))?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*value))
        }
        Operation::Drop { owner } => {
            output.write_str("drop ")?;
            write_entity_id(output, EntityId::Value(*owner))
        }
    }
}

mod control;
use control::{write_origin, write_terminator};
