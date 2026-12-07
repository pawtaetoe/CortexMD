// Actions workflows and `workflow_dispatch` with inputs, read from each workflow's file through
// the Contents API (docs/04 §5).

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::json;
use serde_norway::{Mapping, Value as Yaml};
use vault_core::RepoName;

use super::{Admin, AdminError, AdminResult, PAGE_SIZE, REPO_SCOPE, segment};
use crate::api::{ApiRequest, Method};
use crate::error::ApiError;
use crate::remote::decode;

// Where a repository's own workflow files live; others (as Pages builds) have no file.
const WORKFLOW_FOLDER: &str = ".github/workflows/";
const DISPATCH: &str = "workflow_dispatch";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InputType {
    String,
    Boolean,
    Choice,
    Number,
    Environment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorkflowInput {
    pub name: String,
    pub description: Option<String>,
    pub required: bool,
    pub default: Option<String>,
    #[serde(rename = "type")]
    pub input_type: InputType,
    pub options: Vec<String>,
}

// `dispatchable`: the file is active and takes `workflow_dispatch`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Workflow {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub dispatchable: bool,
    pub inputs: Vec<WorkflowInput>,
}

#[derive(Deserialize)]
struct RestWorkflow {
    id: u64,
    name: String,
    path: String,
    state: String,
}

#[derive(Deserialize)]
struct RestContent {
    #[serde(default)]
    content: String,
    #[serde(default)]
    encoding: String,
}

impl Admin<'_> {
    // Each active workflow's file is read for its dispatch inputs.
    pub fn workflows(&self, repo: &RepoName) -> AdminResult<Vec<Workflow>> {
        let path = format!("/repos/{repo}/actions/workflows");
        let listed: Vec<RestWorkflow> =
            self.list(repo, REPO_SCOPE, &path, Some("workflows"), PAGE_SIZE)?;
        listed
            .into_iter()
            .map(|workflow| {
                let readable =
                    workflow.state == "active" && workflow.path.starts_with(WORKFLOW_FOLDER);
                let file = if readable {
                    self.workflow_file(repo, &workflow.path)?
                } else {
                    None
                };
                let dispatch = file.as_deref().and_then(dispatch_inputs);
                Ok(Workflow {
                    id: workflow.id,
                    name: workflow.name,
                    path: workflow.path,
                    dispatchable: dispatch.is_some(),
                    inputs: dispatch.unwrap_or_default(),
                })
            })
            .collect()
    }

    // `inputs` maps each input's name to its value as text.
    pub fn dispatch(
        &self,
        repo: &RepoName,
        workflow_id: u64,
        git_ref: &str,
        inputs: &BTreeMap<String, String>,
    ) -> AdminResult<()> {
        let path = format!("/repos/{repo}/actions/workflows/{workflow_id}/dispatches");
        self.act_with(
            repo,
            Method::Post,
            path,
            json!({ "ref": git_ref, "inputs": inputs }),
        )?;
        Ok(())
    }

    // The file's text on the default branch; None when it is gone or too large to send.
    fn workflow_file(&self, repo: &RepoName, path: &str) -> AdminResult<Option<String>> {
        let encoded: Vec<String> = path.split('/').map(segment).collect::<AdminResult<_>>()?;
        let request = ApiRequest::get(format!("/repos/{repo}/contents/{}", encoded.join("/")));
        let body = match self.remote.call(&request) {
            Ok(body) => body,
            Err(ApiError::Refused { status: 404, .. }) => return Ok(None),
            Err(error) => {
                return Err(AdminError::from_api(
                    error,
                    self.remote.refusal(),
                    Some(repo),
                    REPO_SCOPE,
                ));
            }
        };
        let file: RestContent = decode(body).map_err(AdminError::from_decode)?;
        if file.encoding != "base64" {
            return Ok(None);
        }
        let packed: String = file.content.split_whitespace().collect();
        let bytes = STANDARD
            .decode(packed)
            .map_err(|error| AdminError::Invalid(format!("a workflow file's base64: {error}")))?;
        Ok(String::from_utf8(bytes).ok())
    }
}

// The inputs `workflow_dispatch` takes, or None when the workflow doesn't take it (or its
// file isn't YAML).
fn dispatch_inputs(text: &str) -> Option<Vec<WorkflowInput>> {
    let file: Yaml = serde_norway::from_str(text).ok()?;
    let file = file.as_mapping()?;
    // YAML 1.1 readers turn a bare `on` key into `true`.
    let on = file
        .get(Yaml::String("on".to_owned()))
        .or_else(|| file.get(Yaml::Bool(true)))?;
    match on {
        Yaml::String(event) => (event == DISPATCH).then(Vec::new),
        Yaml::Sequence(events) => events
            .iter()
            .any(|event| event.as_str() == Some(DISPATCH))
            .then(Vec::new),
        Yaml::Mapping(events) => {
            let dispatch = events.get(Yaml::String(DISPATCH.to_owned()))?;
            let inputs = dispatch.get("inputs").and_then(Yaml::as_mapping);
            Some(inputs.map(read_inputs).unwrap_or_default())
        }
        _ => None,
    }
}

fn read_inputs(inputs: &Mapping) -> Vec<WorkflowInput> {
    inputs
        .iter()
        .filter_map(|(name, spec)| {
            let name = scalar(name)?;
            let input_type = match spec.get("type").and_then(Yaml::as_str) {
                Some("boolean") => InputType::Boolean,
                Some("choice") => InputType::Choice,
                Some("number") => InputType::Number,
                Some("environment") => InputType::Environment,
                _ => InputType::String,
            };
            let options = spec
                .get("options")
                .and_then(Yaml::as_sequence)
                .map(|options| options.iter().filter_map(scalar).collect())
                .unwrap_or_default();
            Some(WorkflowInput {
                name,
                description: spec.get("description").and_then(scalar),
                required: spec
                    .get("required")
                    .and_then(Yaml::as_bool)
                    .unwrap_or(false),
                default: spec.get("default").and_then(scalar),
                input_type,
                options,
            })
        })
        .collect()
}

// A string, number or boolean as text.
fn scalar(value: &Yaml) -> Option<String> {
    match value {
        Yaml::String(text) => Some(text.clone()),
        Yaml::Bool(flag) => Some(flag.to_string()),
        Yaml::Number(number) => Some(number.to_string()),
        _ => None,
    }
}
