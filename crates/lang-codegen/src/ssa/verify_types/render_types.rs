//! SSA type and Map operation rendering for the deterministic debug renderer.
use std::fmt::{self, Write};

use crate::ssa::{
    model::{ChannelEnd, ClosureCaptureMode, EntityId, Operation, SsaTypeKind},
    render::{write_callable_signature, write_entity_id, write_type_id, write_type_ids},
};

pub(in crate::ssa) mod map {
    use super::*;

    pub(in crate::ssa) fn write_operation(
        output: &mut String,
        operation: &Operation,
    ) -> fmt::Result {
        match operation {
            Operation::MapIterationFirst { source } => {
                write!(output, "map.iteration.first %l{}", source.index())
            }
            Operation::MapIterationHasNext { source, cursor }
            | Operation::MapIterationNext { source, cursor }
            | Operation::MapIterationKeyLoan { source, cursor }
            | Operation::MapIterationValueLoan { source, cursor } => {
                let name = match operation {
                    Operation::MapIterationHasNext { .. } => "has_next",
                    Operation::MapIterationNext { .. } => "next",
                    Operation::MapIterationKeyLoan { .. } => "key_loan",
                    Operation::MapIterationValueLoan { .. } => "value_loan",
                    _ => unreachable!("matched Map iteration operation"),
                };
                write!(
                    output,
                    "map.iteration.{name} %l{}, %v{}",
                    source.index(),
                    cursor.index()
                )
            }
            Operation::MapConsume { owner, map_type } => {
                output.write_str("map.consume ")?;
                write_entity_id(output, EntityId::Value(*owner))?;
                output.write_str(", ")?;
                write_type_id(output, *map_type)
            }
            Operation::MapConstruct { map_type } => {
                output.write_str("map.construct ")?;
                write_type_id(output, *map_type)
            }
            Operation::MapSize { owner } => {
                output.write_str("map.size ")?;
                write_entity_id(output, *owner)
            }
            Operation::MapContains { owner, key } => {
                output.write_str("map.contains ")?;
                write_entity_id(output, *owner)?;
                output.write_str(", ")?;
                write_entity_id(output, *key)
            }
            Operation::MapRequireValue { source, key } => {
                write!(output, "map.require_value %l{}, ", source.index())?;
                write_entity_id(output, *key)
            }
            Operation::MapWithValue {
                source,
                key,
                action,
            } => {
                write!(output, "map.with_value %l{}, ", source.index())?;
                write_entity_id(output, *key)?;
                write!(output, ", %l{}", action.index())
            }
            Operation::MapGet { owner, key } => {
                output.write_str("map.get ")?;
                write_entity_id(output, *owner)?;
                output.write_str(", ")?;
                write_entity_id(output, *key)
            }
            Operation::MapResultUnwrap { result } => {
                output.write_str("map.result.unwrap ")?;
                write_entity_id(output, EntityId::Value(*result))
            }
            Operation::MapPut { owner, key, value } => {
                output.write_str("map.put ")?;
                write_entity_id(output, EntityId::Value(*owner))?;
                output.write_str(", ")?;
                write_entity_id(output, EntityId::Value(*key))?;
                output.write_str(", ")?;
                write_entity_id(output, EntityId::Value(*value))
            }
            Operation::MapPutInout { loan, key, value } => {
                output.write_str("map.put.inout ")?;
                write_entity_id(output, EntityId::Loan(*loan))?;
                output.write_str(", ")?;
                write_entity_id(output, EntityId::Value(*key))?;
                output.write_str(", ")?;
                write_entity_id(output, EntityId::Value(*value))
            }
            Operation::MapRemove { owner, key } => {
                output.write_str("map.remove ")?;
                write_entity_id(output, EntityId::Value(*owner))?;
                output.write_str(", ")?;
                write_entity_id(output, *key)
            }
            Operation::MapRemoveInout { loan, key } => {
                output.write_str("map.remove.inout ")?;
                write_entity_id(output, EntityId::Loan(*loan))?;
                output.write_str(", ")?;
                write_entity_id(output, *key)
            }
            _ => Err(fmt::Error),
        }
    }
}

pub(in crate::ssa) fn write_type_kind(output: &mut String, kind: &SsaTypeKind) -> fmt::Result {
    match kind {
        SsaTypeKind::ScopedOwningCallable => {
            output.write_str("experimental.scoped-owning-callable")
        }
        SsaTypeKind::Thread { result } => write!(output, "thread<t{}>", result.index()),
        SsaTypeKind::ChannelEndpoint { element, end } => match end {
            ChannelEnd::Sender => write!(output, "sender<t{}>", element.index()),
            ChannelEnd::Receiver => write!(output, "receiver<t{}>", element.index()),
        },
        SsaTypeKind::NetHandle => output.write_str("net_handle"),
        SsaTypeKind::FileHandle => output.write_str("file_handle"),
        SsaTypeKind::Unit => output.write_str("unit"),
        SsaTypeKind::Uninhabited => output.write_str("uninhabited"),
        SsaTypeKind::Boolean => output.write_str("bool"),
        SsaTypeKind::Char => output.write_str("char"),
        SsaTypeKind::Float32 => output.write_str("f32"),
        SsaTypeKind::Float64 => output.write_str("f64"),
        SsaTypeKind::Integer { bits, signed } => {
            write!(output, "{}{bits}", if *signed { 'i' } else { 'u' })
        }
        SsaTypeKind::Opaque { name, ownership } => {
            write!(output, "opaque {name:?} {:?}", ownership)
        }
        SsaTypeKind::ZeroSized { name, ownership } => {
            write!(output, "zst {name:?} {:?}", ownership)
        }
        SsaTypeKind::Aggregate {
            name,
            fields,
            ownership,
        } => {
            write!(output, "aggregate {name:?} {:?} (", ownership)?;
            write_type_ids(output, fields)?;
            output.push(')');
            Ok(())
        }
        SsaTypeKind::TaggedUnion {
            name,
            variants,
            ownership,
        } => {
            write!(output, "tagged_union {name:?} {:?} (", ownership)?;
            write_type_ids(output, variants)?;
            output.push(')');
            Ok(())
        }
        SsaTypeKind::HeapOwner {
            name,
            payload,
            boxed,
        } => {
            write!(output, "heap_owner {name:?}")?;
            if let Some(payload) = payload {
                output.write_str(" payload ")?;
                write_type_id(output, *payload)?;
            } else {
                output.write_str(" <declared>")?;
            }
            if *boxed {
                output.write_str(" intrinsic_box")?;
            }
            Ok(())
        }
        SsaTypeKind::SharedOwner { name, payload } => {
            write!(output, "shared_owner {name:?}")?;
            if let Some(payload) = payload {
                output.write_str(" payload ")?;
                write_type_id(output, *payload)?;
            } else {
                output.write_str(" <declared>")?;
            }
            Ok(())
        }
        SsaTypeKind::StringOwner => output.write_str("string_owner"),
        SsaTypeKind::NullableHandle { inner } => {
            output.write_str("nullable_handle<")?;
            write_type_id(output, *inner)?;
            output.push('>');
            Ok(())
        }
        SsaTypeKind::InlineNullable { inner, niche } => {
            let form = if *niche { "niche" } else { "inline" };
            write!(output, "nullable_{form}<")?;
            write_type_id(output, *inner)?;
            output.push('>');
            Ok(())
        }
        SsaTypeKind::SequentialContainer { kind, element } => {
            write!(output, "container {kind:?}<")?;
            write_type_id(output, *element)?;
            output.push('>');
            Ok(())
        }
        SsaTypeKind::RangeView { source } => {
            output.write_str("range_view<")?;
            write_type_id(output, *source)?;
            output.write_str(">")
        }
        SsaTypeKind::MapContainer { kind, key, value } => {
            write!(output, "map {kind:?}<")?;
            write_type_id(output, *key)?;
            output.write_str(", ")?;
            write_type_id(output, *value)?;
            output.push('>');
            Ok(())
        }
        SsaTypeKind::SharedReference { target } => {
            output.write_str("shared_ref<")?;
            write_type_id(output, *target)?;
            output.push('>');
            Ok(())
        }
        SsaTypeKind::ExclusiveReference { target } => {
            output.write_str("exclusive_ref<")?;
            write_type_id(output, *target)?;
            output.push('>');
            Ok(())
        }
        SsaTypeKind::FunctionPointer { signature } => {
            output.write_str("function_pointer ")?;
            write_callable_signature(output, signature)
        }
        SsaTypeKind::CallableView { signature } => {
            output.write_str("callable_view ")?;
            write_callable_signature(output, signature)
        }
        SsaTypeKind::ConcreteClosure {
            name,
            signature,
            environment,
            captures,
        } => {
            write!(output, "closure {name:?} env ")?;
            write_type_id(output, *environment)?;
            output.write_str(" captures (")?;
            for (index, capture) in captures.iter().enumerate() {
                if index != 0 {
                    output.write_str(", ")?;
                }
                output.write_str(match capture.mode {
                    ClosureCaptureMode::Shared => "shared ",
                    ClosureCaptureMode::Owned => "owned ",
                    ClosureCaptureMode::Exclusive => "exclusive ",
                })?;
                write_type_id(output, capture.ty)?;
            }
            output.write_str(") ")?;
            write_callable_signature(output, signature)
        }
    }
}
