use super::{PluginManifest, is_identifier};
use schemars::JsonSchema;
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DependencyChoice {
    #[schemars(regex(pattern = r"^[a-z][a-z0-9_]{0,31}$"))]
    pub alias: String,
    #[schemars(length(min = 1, max = 8))]
    pub one_of: Vec<DependencyMember>,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DependencyMember {
    pub plugin_id: String,
    pub version_range: String,
}

/// The installed version and availability of each plugin in one application.
pub type InstalledSet = BTreeMap<String, InstalledPlugin>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPlugin {
    pub version: String,
    pub enabled: bool,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ChoiceError {
    #[error("undeclared dependency alias {0}")]
    Undeclared(String),
    #[error("no available member for dependency alias {0}")]
    Missing(String),
    #[error("multiple available members for dependency alias {0}")]
    Ambiguous(String),
    #[error("incompatible member version for dependency alias {0}")]
    VersionMismatch(String),
}

/// A target in an existing plugin ID field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetRef<'a> {
    Plugin(&'a str),
    Dependency(&'a str),
}

impl<'a> TargetRef<'a> {
    pub fn parse(value: &'a str) -> Option<Self> {
        if let Some(alias) = value.strip_prefix('@') {
            valid_alias(alias).then_some(Self::Dependency(alias))
        } else {
            (!value.is_empty() && value.len() <= 128 && !value.contains('@'))
                .then_some(Self::Plugin(value))
        }
    }
}

pub(super) fn valid_alias(alias: &str) -> bool {
    alias.len() <= 32
        && alias.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && alias
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub(crate) fn valid_relative_suffix(suffix: &str) -> bool {
    is_identifier(suffix) && !suffix.starts_with("plugin.")
}

fn version_matches(range: &str, version: &str) -> bool {
    VersionReq::parse(range)
        .ok()
        .zip(Version::parse(version).ok())
        .is_some_and(|(range, version)| range.matches(&version))
}

impl DependencyChoice {
    fn resolve<'v>(
        &self,
        reachable_version: impl Fn(&str) -> Option<&'v str>,
    ) -> Result<&str, ChoiceError> {
        let mut resolved = None;
        let mut version_mismatch = false;
        for member in &self.one_of {
            let Some(version) = reachable_version(&member.plugin_id) else {
                continue;
            };
            if !version_matches(&member.version_range, version) {
                version_mismatch = true;
                continue;
            }
            if resolved.replace(member.plugin_id.as_str()).is_some() {
                return Err(ChoiceError::Ambiguous(self.alias.clone()));
            }
        }
        resolved.ok_or_else(|| {
            if version_mismatch {
                ChoiceError::VersionMismatch(self.alias.clone())
            } else {
                ChoiceError::Missing(self.alias.clone())
            }
        })
    }
}

impl PluginManifest {
    pub fn dependency_choice(&self, alias: &str) -> Option<&DependencyChoice> {
        self.dependency_choices
            .iter()
            .find(|choice| choice.alias == alias)
    }

    pub(super) fn declares_direct_dependency(&self, plugin_id: &str) -> bool {
        self.dependencies
            .iter()
            .any(|dependency| dependency.plugin_id == plugin_id)
    }

    /// Check a declaration that uses a relative page, flow or operation name.
    pub fn declares_relative_target(&self, alias: &str, suffix: &str) -> bool {
        valid_relative_suffix(suffix)
            && self.dependency_choice(alias).is_some_and(|choice| {
                choice.one_of.iter().all(|member| {
                    !suffix
                        .strip_prefix(&member.plugin_id)
                        .is_some_and(|rest| rest.starts_with('.'))
                })
            })
    }

    /// Resolve one reference, including an optional choice. The caller supplies the
    /// version a direct lookup in the same application and mode would reach.
    pub fn resolve_choice<'v>(
        &self,
        alias: &str,
        reachable_version: impl Fn(&str) -> Option<&'v str>,
    ) -> Result<&str, ChoiceError> {
        self.dependency_choice(alias)
            .ok_or_else(|| ChoiceError::Undeclared(alias.to_owned()))?
            .resolve(reachable_version)
    }

    /// Resolve the application's choice bindings. Absent optional choices have no binding.
    pub fn resolve_choices<'v>(
        &self,
        reachable_version: impl Fn(&str) -> Option<&'v str>,
    ) -> Result<BTreeMap<String, String>, ChoiceError> {
        let mut resolved = BTreeMap::new();
        for choice in &self.dependency_choices {
            match choice.resolve(&reachable_version) {
                Ok(plugin_id) => {
                    resolved.insert(choice.alias.clone(), plugin_id.to_owned());
                }
                Err(ChoiceError::Missing(_)) if choice.optional => {}
                Err(error) => return Err(error),
            }
        }
        Ok(resolved)
    }

    pub fn dependencies_satisfied(&self, installed: &InstalledSet) -> bool {
        self.dependencies.iter().all(|dependency| {
            installed
                .get(&dependency.plugin_id)
                .filter(|plugin| plugin.enabled)
                .map_or(dependency.optional, |plugin| {
                    version_matches(&dependency.version_range, &plugin.version)
                })
        }) && self
            .resolve_choices(|id| {
                installed
                    .get(id)
                    .filter(|plugin| plugin.enabled)
                    .map(|plugin| plugin.version.as_str())
            })
            .is_ok()
    }

    pub fn conflicts_with(&self, other: &Self) -> bool {
        self.conflicts.contains(&other.plugin_id) || other.conflicts.contains(&self.plugin_id)
    }

    /// Whether an installed service target matches a declared dependency.
    /// This match does not replace either plugin's grants or operation authorization.
    pub fn requires(&self, plugin_id: &str, version: &str) -> bool {
        self.dependencies.iter().any(|dependency| {
            dependency.plugin_id == plugin_id && version_matches(&dependency.version_range, version)
        }) || self
            .dependency_choices
            .iter()
            .flat_map(|choice| &choice.one_of)
            .any(|member| {
                member.plugin_id == plugin_id && version_matches(&member.version_range, version)
            })
    }
}
