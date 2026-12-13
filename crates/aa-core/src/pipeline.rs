use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PipelineSpec {
    pub pipeline: PipelineHeader,
    pub steps: Vec<PipelineStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipelineHeader {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PipelineStep {
    pub id: String,
    pub command: String,
    #[serde(default)]
    pub args: BTreeMap<String, toml::Value>,
}

pub fn parse_pipeline_toml(raw: &str) -> Result<PipelineSpec, CoreError> {
    let spec: PipelineSpec = toml::from_str(raw)?;
    if spec.pipeline.name.trim().is_empty() {
        return Err(CoreError::InvalidConfig(
            "pipeline.name must not be empty".to_owned(),
        ));
    }
    if spec.steps.is_empty() {
        return Err(CoreError::InvalidConfig(
            "pipeline must declare at least one [[steps]] entry".to_owned(),
        ));
    }
    Ok(spec)
}

pub fn parse_pipeline_file(path: &Path) -> Result<PipelineSpec, CoreError> {
    let raw = fs::read_to_string(path).map_err(|source| CoreError::IoPath {
        path: path.to_path_buf(),
        source,
    })?;
    parse_pipeline_toml(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_spec_pipeline_toml() {
        let toml_src = r#"
[pipeline]
name = "re-port-harden-sim"

[[steps]]
id = "harden_crate"
command = "lang.gate"
args = { lang = "rust", strict = true }
"#;
        let parsed = parse_pipeline_toml(toml_src).unwrap();
        assert_eq!(parsed.pipeline.name, "re-port-harden-sim");
        assert_eq!(parsed.steps.len(), 1);
        assert_eq!(parsed.steps[0].command, "lang.gate");
    }
}
