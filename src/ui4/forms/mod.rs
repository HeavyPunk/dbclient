pub mod add_record_to_object;
pub mod custom_query;
pub mod update_record_of_object;

use crate::core::proto;

pub fn drafts_into_fields(
    drafts: &[String],
    initial_fields: &[proto::common::DbField],
) -> anyhow::Result<Vec<proto::common::DbField>> {
    if drafts.len() != initial_fields.len() {
        anyhow::bail!("draft and field counts do not match");
    }

    drafts
        .iter()
        .zip(initial_fields)
        .map(|(draft, initial_field)| {
            let initial_field = initial_field
                .field
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("field has no type"))?;
            let field = proto::common::db_field::Field::field_from_string(draft, initial_field)?;
            Ok(proto::common::DbField { field: Some(field) })
        })
        .collect()
}
