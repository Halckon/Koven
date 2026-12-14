//! Aggregate and tagged instruction lowering.
use super::super::*;

impl<'ctx, 'llvm, 'ssa, 'functions, 'sources>
    FunctionLowerer<'ctx, 'llvm, 'ssa, 'functions, 'sources>
{
    pub(super) fn lower_instruction_aggregate(
        &mut self,
        instruction: &Instruction,
        results: Vec<ValueId>,
    ) -> Result<(), LlvmAdapterError> {
        match &instruction.operation {
            Operation::AggregateConstruct { aggregate, fields } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count(
                        "aggregate construct",
                        1,
                        results.len(),
                    ));
                };
                let fields = fields
                    .iter()
                    .map(|field| self.value(*field))
                    .collect::<Result<Vec<_>, _>>()?;
                let value = aggregate::construct(
                    &self.builder,
                    self.dependencies.type_map,
                    *aggregate,
                    &fields,
                    &value_name(*result),
                )?;
                self.values.insert(*result, value.into());
            }
            Operation::AggregateProject { aggregate, field } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("aggregate project", 1, results.len()));
                };
                let value = aggregate::project(
                    &self.builder,
                    self.struct_value(*aggregate)?,
                    *field,
                    &value_name(*result),
                )?;
                self.values.insert(*result, value);
            }
            Operation::AggregateExplode { aggregate } => {
                let names = results.iter().copied().map(value_name).collect::<Vec<_>>();
                let values =
                    aggregate::explode(&self.builder, self.struct_value(*aggregate)?, &names)?;
                self.values.extend(results.iter().copied().zip(values));
            }
            Operation::AggregateCopyExplode { aggregate } => {
                let names = results.iter().copied().map(value_name).collect::<Vec<_>>();
                let values =
                    aggregate::explode(&self.builder, self.struct_value(*aggregate)?, &names)?;
                self.values.extend(results.iter().copied().zip(values));
            }
            Operation::TaggedConstruct {
                tagged: tagged_type,
                variant,
                payload,
            } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("tagged construct", 1, results.len()));
                };
                let value = tagged::construct(
                    &self.builder,
                    self.dependencies.type_map,
                    *tagged_type,
                    *variant,
                    self.struct_value(*payload)?,
                    &value_name(*result),
                )?;
                self.values.insert(*result, value.into());
            }
            Operation::TaggedPayloadPlace { owner, variant } => {
                let result = place_result(instruction)?;
                let tagged_type = value_type(self.function, *owner)?;
                let name = format!("p{}", result.index());
                let layout = self.dependencies.type_map.tagged_layout(tagged_type)?;
                let value = self.struct_value(*owner)?;
                if value.get_type() != layout.value {
                    return Err(LlvmAdapterError::InvalidSsa(
                        "tagged payload place has invalid owner".to_owned(),
                    ));
                }
                let storage =
                    self.place_alloca(result, layout.value.into(), &format!("{name}.owner"))?;
                self.builder.build_store(storage, value)?;
                let pointer = tagged::payload_from_place(
                    &self.builder,
                    self.dependencies.type_map,
                    tagged_type,
                    *variant,
                    storage,
                    &name,
                )?;
                self.places.insert(result, pointer);
            }
            Operation::TaggedTake { owner, variant } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("tagged take", 1, results.len()));
                };
                let tagged_type = value_type(self.function, *owner)?;
                let name = value_name(*result);
                let layout = self.dependencies.type_map.tagged_layout(tagged_type)?;
                let tagged_type = layout.value;
                let payload = *layout
                    .payloads
                    .get(*variant)
                    .ok_or_else(|| unsupported("invalid tagged take variant"))?;
                // Reuse one stack slot even if a guarded take executes in a loop.
                let scratch = self.entry_alloca(tagged_type.into(), &format!("{name}.owner"))?;
                self.builder
                    .build_store(scratch, self.struct_value(*owner)?)?;
                let place = self.builder.build_struct_gep(
                    tagged_type,
                    scratch,
                    1,
                    &format!("{name}.payload"),
                )?;
                let value = self.builder.build_load(payload, place, &name)?;
                self.values.insert(*result, value);
            }
            Operation::TaggedDiscriminant { owner } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count(
                        "tagged discriminant",
                        1,
                        results.len(),
                    ));
                };
                let tagged_type = value_type(self.function, *owner)?;
                let tag = tagged::discriminant(
                    &self.builder,
                    self.dependencies.type_map,
                    tagged_type,
                    self.struct_value(*owner)?,
                    &value_name(*result),
                )?;
                self.values.insert(*result, tag.into());
            }
            Operation::SharedTaggedPayloadLoan { base, variant } => {
                let [EntityId::Loan(result)] = instruction.results.as_slice() else {
                    return Err(invalid_result_count(
                        "shared tagged payload loan",
                        1,
                        instruction.results.len(),
                    ));
                };
                let source = PlaceAccess::Loan(*base);
                let pointer = tagged::payload_from_place(
                    &self.builder,
                    self.dependencies.type_map,
                    access_type(self.function, source)?,
                    *variant,
                    self.access(source)?,
                    &format!("l{}", result.index()),
                )?;
                self.loans.insert(*result, pointer);
            }
            Operation::BorrowedTaggedDiscriminant { source } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count(
                        "borrowed tagged discriminant",
                        1,
                        results.len(),
                    ));
                };
                let source = PlaceAccess::Loan(*source);
                let tag = tagged::discriminant_from_place(
                    &self.builder,
                    self.dependencies.type_map,
                    access_type(self.function, source)?,
                    self.access(source)?,
                    &value_name(*result),
                )?;
                self.values.insert(*result, tag.into());
            }
            _ => {
                return Err(unsupported(
                    "internal dispatch invariant violated: operation belongs to another lowering family",
                ));
            }
        }
        Ok(())
    }
}
