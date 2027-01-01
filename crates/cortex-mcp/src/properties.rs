// The kb_set_properties tool: a page's tags, status and the user's own properties. vault-core
// refuses the keys that are the user's alone, such as write_policy.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use serde_json::Value;
use vault_core::{ProjectedEdit, VaultError, YamlValue};

use crate::builders::written;
use crate::params::SetPropertiesParams;
use crate::reply;
use crate::server::{Access, CortexMcp, guest_edit, rev_hash};

#[tool_router(router = properties_router, vis = "pub(crate)")]
impl CortexMcp {
    #[tool(
        description = "Sets or, with null, removes properties in a note's frontmatter, all or nothing, if rev_hash is still current and the note's write_policy allows. Takes tags (a list of text, replacing the whole list), status (active, review, backlog, done or archived) and the user's own properties, each text, a number, true or false, or a list of those. Other built-in keys are refused: use kb_rename_note for title and cal_move_event for an event's date. Returns the new rev_hash."
    )]
    async fn kb_set_properties(
        &self,
        Parameters(params): Parameters<SetPropertiesParams>,
    ) -> CallToolResult {
        let result = self
            .on_parsed(
                &params.path,
                Access::Write,
                move |vault, actor, side, path, lens| {
                    let expected = rev_hash(&params.rev_hash)?;
                    let edits = params
                        .properties
                        .iter()
                        .map(|(key, value)| Ok((key.as_str(), yaml_value(value)?)))
                        .collect::<Result<Vec<_>, VaultError>>()?;
                    let rev = match lens {
                        Some(lens) => {
                            let edit = ProjectedEdit::SetProperties { edits: &edits };
                            guest_edit(vault, actor, side, &path, lens, &edit, &expected)?.0
                        }
                        None => vault.set_properties(&path, &edits, &expected, actor)?,
                    };
                    Ok(written(side, &path, &rev))
                },
            )
            .await;
        reply::json(result)
    }
}

// `null` removes a key.
fn yaml_value(value: &Value) -> Result<Option<YamlValue>, VaultError> {
    match value {
        Value::Null => Ok(None),
        value => serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|_| VaultError::FrontmatterInvalid),
    }
}
