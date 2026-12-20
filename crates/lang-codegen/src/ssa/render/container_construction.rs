//! Preserve the construction order of values and synchronous initializer loans.
use super::{EntityId, Operation, Write, fmt, write_entity_id, write_entity_ids, write_type_id};

pub(super) fn write(output: &mut String, operation: &Operation) -> fmt::Result {
    match operation {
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
            arguments,
        } => {
            output.write_str("container.generate ")?;
            write_type_id(output, *container)?;
            output.write_str(", ")?;
            write_entity_id(output, EntityId::Value(*length))?;
            write!(output, ", @f{}", initializer.index())?;
            for argument in arguments {
                output.write_str(", ")?;
                write_entity_id(output, *argument)?;
            }
            Ok(())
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
        _ => unreachable!("container construction renderer dispatch"),
    }
}
