//! Bundle declarations and the bundle.json contract.
use super::*;
use crate::PluginManifest;
use crate::bridge::{BRIDGE_VERSION, BridgePermission};
use crate::manifest::FlowRef;
use crate::ui::{
    NativeCapability, UI_FILE_MAX_ACCEPT, UI_FILE_MAX_BYTES, UiFileInput, UiFileUpload,
};

/// A bundle's private file input and its host-only storage routes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BundleUploadSlot {
    #[schemars(regex(pattern = r"^[A-Za-z0-9_]{1,64}$"))]
    pub id: String,
    /// Exact MIME types, lowercase and without wildcards or parameters.
    #[schemars(length(min = 1, max = UI_FILE_MAX_ACCEPT))]
    pub accept: Vec<String>,
    #[schemars(range(min = 1, max = UI_FILE_MAX_BYTES))]
    pub max_bytes: u64,
    pub protected: bool,
    /// The same prepare, complete and purpose contract as a declarative file input.
    pub upload: UiFileUpload,
    /// Owner-scoped query taking `{fileId}` and returning a short-lived `readUrl`.
    pub read_operation: String,
}

impl BundleUploadSlot {
    pub fn accepts_capability(&self, name: NativeCapability) -> bool {
        match name {
            NativeCapability::SelectFile => true,
            NativeCapability::SelectImage | NativeCapability::Camera => {
                self.accept.iter().all(|mime| mime.starts_with("image/"))
            }
            NativeCapability::DocumentCapture => {
                self.protected && self.accept.iter().any(|mime| mime == "image/jpeg")
            }
            _ => false,
        }
    }

    fn validate_routes(&self, manifest: &PluginManifest) -> bool {
        let user_operations = manifest.user_operation_ids();
        let resolve = |id: &str| {
            id.strip_prefix(&manifest.plugin_id)?.strip_prefix('.')?;
            manifest
                .operation(id)
                .filter(|op| op.sealed.is_none() && user_operations.contains(id))
        };
        let Some(prepare) = resolve(&self.upload.prepare_operation) else {
            return false;
        };
        let Some(complete) = resolve(&self.upload.complete_operation) else {
            return false;
        };
        let Some(read) = resolve(&self.read_operation) else {
            return false;
        };
        prepare.is_command()
            && complete.is_command()
            && read.is_query()
            && read.owner_scoped
            && operation_fields(
                &prepare.input_schema,
                &[
                    ("commandId", "string"),
                    ("purpose", "string"),
                    ("fileName", "string"),
                    ("contentType", "string"),
                    ("sizeBytes", "integer"),
                    ("sha256", "string"),
                ],
                true,
            )
            && operation_fields(
                &prepare.output_schema,
                &[
                    ("fileId", "string"),
                    ("contentType", "string"),
                    ("sizeBytes", "integer"),
                    ("sha256", "string"),
                    ("ready", "boolean"),
                ],
                false,
            )
            && prepare
                .output_schema
                .pointer("/properties/uploadUrl")
                .is_some()
            && operation_fields(
                &complete.input_schema,
                &[("commandId", "string"), ("fileId", "string")],
                true,
            )
            && operation_fields(&complete.output_schema, &[("fileId", "string")], true)
            && operation_fields(&read.input_schema, &[("fileId", "string")], true)
            && operation_fields(&read.output_schema, &[("readUrl", "string")], false)
    }
}

fn operation_fields(
    schema: &serde_json::Value,
    fields: &[(&str, &str)],
    exact_input: bool,
) -> bool {
    let Some(properties) = schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
    else {
        return false;
    };
    let Some(required) = schema.get("required").and_then(serde_json::Value::as_array) else {
        return false;
    };
    (!exact_input || required.len() == fields.len())
        && fields.iter().all(|(key, kind)| {
            required.iter().any(|name| name == key)
                && properties.get(*key).is_some_and(|property| {
                    let property = property
                        .get("$ref")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|path| path.strip_prefix('#'))
                        .and_then(|path| schema.pointer(path))
                        .unwrap_or(property);
                    property
                        .get("type")
                        .is_some_and(|field_type| field_type == kind)
                })
        })
}

fn valid_uploads(uploads: &[BundleUploadSlot]) -> bool {
    let mut ids = BTreeSet::new();
    uploads.len() <= MAX_BUNDLE_UPLOADS
        && uploads.iter().all(|slot| {
            crate::ui::valid_name(&slot.id)
                && ids.insert(&slot.id)
                && crate::manifest::is_identifier(&slot.read_operation)
                && UiFileInput {
                    accept: slot.accept.clone(),
                    max_bytes: slot.max_bytes,
                    upload: slot.upload.clone(),
                }
                .is_valid()
        })
}

/// A web bundle of a plugin version: in the manifest
/// (`clientExtensions.webBundles`) its identity, digest, size and bridge;
/// in the client catalog also where to fetch it and what the application granted
/// (`urls`, `files`, `permissions`, set by Core only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WebBundleDecl {
    /// `[a-z0-9][a-z0-9-]{0,63}`, what [`crate::ui::UiBundleRef::id`] names.
    pub id: String,
    /// SHA-256 of the `.fwb` file, 64 lowercase hex digits.
    #[schemars(regex(pattern = r"^[0-9a-f]{64}$"))]
    pub sha256: String,
    /// Bytes of the `.fwb` file, at most [`MAX_WEB_BUNDLE_BYTES`].
    pub size: u64,
    /// The bridge version the bundle speaks at least, `1..=BRIDGE_VERSION`;
    /// equal to `bundle.json`'s.
    pub bridge: u32,
    /// The signed journey references, in the same order and spelling as `bundle.json`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_BUNDLE_FLOWS))]
    pub flows: Vec<FlowRef>,
    /// Signed upload slots, in the same order as the other bundle declaration.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_BUNDLE_UPLOADS))]
    pub uploads: Vec<BundleUploadSlot>,
    /// The bundle sells digital goods or services: Core never selects it for
    /// a client under App Store rules (no in-app purchase capability yet).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub digital_goods: bool,
    /// Catalog only: `https` addresses of the `.fwb` file on the application's
    /// mirrors, in failover order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_WEB_BUNDLE_URLS))]
    pub urls: Vec<String>,
    /// Catalog only, Web and Tauri: `https` base address (ending in `/`) of
    /// the unpacked files, a file at `<files><path>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<String>,
    /// Catalog only: the bridge permissions the application approved for this
    /// bundle. Absent grants none.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub permissions: BTreeSet<BridgePermission>,
}

impl WebBundleDecl {
    pub(crate) fn validate_upload_routes(&self, manifest: &PluginManifest) -> bool {
        self.uploads
            .iter()
            .all(|slot| slot.validate_routes(manifest))
    }

    /// What a manifest may declare: a valid id, a hex digest, a size within
    /// [`MAX_WEB_BUNDLE_BYTES`], a bridge this protocol knows, and none of
    /// the catalog fields.
    pub fn validate_declared(&self) -> Result<(), BundleError> {
        if !crate::ui::valid_bundle_id(&self.id) {
            return Err(BundleError::InvalidDeclaration("id"));
        }
        if !is_sha256_hex(&self.sha256) {
            return Err(BundleError::InvalidDeclaration("sha256"));
        }
        if self.size == 0 || self.size > MAX_WEB_BUNDLE_BYTES {
            return Err(BundleError::InvalidDeclaration("size"));
        }
        if !(1..=BRIDGE_VERSION).contains(&self.bridge) {
            return Err(BundleError::InvalidDeclaration("bridge"));
        }
        if !valid_flow_refs(&self.flows) {
            return Err(BundleError::InvalidDeclaration("flows"));
        }
        if !valid_uploads(&self.uploads) {
            return Err(BundleError::InvalidDeclaration("uploads"));
        }
        if !self.urls.is_empty() || self.files.is_some() || !self.permissions.is_empty() {
            return Err(BundleError::InvalidDeclaration(
                "catalog-only field in a manifest",
            ));
        }
        Ok(())
    }

    /// What a client accepts from the catalog: the declared form with at
    /// least one and at most [`MAX_WEB_BUNDLE_URLS`] `https` addresses and,
    /// when present, an `https` files base ending in `/`. The bridge may be
    /// above this protocol's (Core matched it with the host's).
    pub fn validate_catalog(&self) -> Result<(), BundleError> {
        if !crate::ui::valid_bundle_id(&self.id)
            || !is_sha256_hex(&self.sha256)
            || self.size == 0
            || self.size > MAX_WEB_BUNDLE_BYTES
            || self.bridge == 0
            || !valid_flow_refs(&self.flows)
            || !valid_uploads(&self.uploads)
        {
            return Err(BundleError::InvalidDeclaration("catalog entry"));
        }
        if self.urls.is_empty()
            || self.urls.len() > MAX_WEB_BUNDLE_URLS
            || !self.urls.iter().all(|url| is_https_url(url))
        {
            return Err(BundleError::InvalidDeclaration("urls"));
        }
        if self
            .files
            .as_deref()
            .is_some_and(|files| !is_https_url(files) || !files.ends_with('/'))
        {
            return Err(BundleError::InvalidDeclaration("files"));
        }
        Ok(())
    }

    /// The declaration as the manifest holds it: without the catalog fields.
    pub fn declared(&self) -> Self {
        Self {
            urls: Vec::new(),
            files: None,
            permissions: BTreeSet::new(),
            ..self.clone()
        }
    }
}

/// `bundle.json`: what the bundle opens, the bridge it speaks and what of the
/// bridge and the plugin it asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BundleManifest {
    /// The declaration's id.
    pub id: String,
    /// The entry document, the only HTML file (default `index.html`).
    #[serde(default = "default_entry")]
    pub entry: String,
    /// The bridge version it speaks at least; the declaration's.
    pub bridge: u32,
    /// Bridge permissions it asks for; the application approves them.
    #[serde(default)]
    pub permissions: BTreeSet<BridgePermission>,
    /// Wire ids of the plugin operations it calls: user operations of the
    /// manifest, never transient ones.
    #[serde(default)]
    #[schemars(length(max = MAX_BUNDLE_OPERATIONS))]
    pub operations: BTreeSet<String>,
    /// Journeys the bundle starts, from this plugin or its declared dependencies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_BUNDLE_FLOWS))]
    pub flows: Vec<FlowRef>,
    /// Signed upload slots, in the same order as the other bundle declaration.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_BUNDLE_UPLOADS))]
    pub uploads: Vec<BundleUploadSlot>,
    /// Host capabilities it starts with `host.capability`: a subset of the
    /// manifest's `clientExtensions.nativeCapabilities`.
    #[serde(default)]
    pub capabilities: BTreeSet<NativeCapability>,
    /// Locales it ships texts for (`zh-CN`, `en`).
    #[serde(default)]
    #[schemars(length(max = MAX_BUNDLE_LOCALES))]
    pub locales: Vec<String>,
}

fn valid_flow_refs(flows: &[FlowRef]) -> bool {
    let mut seen = BTreeSet::new();
    flows.len() <= MAX_BUNDLE_FLOWS
        && flows
            .iter()
            .all(|flow| flow.is_valid() && seen.insert(flow))
}

fn default_entry() -> String {
    DEFAULT_BUNDLE_ENTRY.to_owned()
}

impl BundleManifest {
    /// Reads `bundle.json`: at most [`MAX_BUNDLE_MANIFEST_BYTES`], strict
    /// fields, then [`Self::validate`].
    pub fn from_json(bytes: &[u8]) -> Result<Self, BundleError> {
        if bytes.len() > MAX_BUNDLE_MANIFEST_BYTES {
            return Err(BundleError::InvalidBundleManifest(
                "bundle.json is too large",
            ));
        }
        let manifest: Self = serde_json::from_slice::<serde_json::Value>(bytes)
            .and_then(crate::json::from_value)
            .map_err(|_| BundleError::InvalidBundleManifest("invalid bundle.json"))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// The rules that need nothing else: a valid id, an HTML entry at a
    /// bundle path, a bridge this protocol knows, bounded operation and
    /// locale lists of well-formed names.
    pub fn validate(&self) -> Result<(), BundleError> {
        if !crate::ui::valid_bundle_id(&self.id) {
            return Err(BundleError::InvalidBundleManifest("id"));
        }
        if !is_bundle_path(&self.entry) || extension(&self.entry) != Some("html") {
            return Err(BundleError::InvalidBundleManifest("entry"));
        }
        if !(1..=BRIDGE_VERSION).contains(&self.bridge) {
            return Err(BundleError::UnsupportedBridge(self.bridge));
        }
        if self.operations.len() > MAX_BUNDLE_OPERATIONS
            || !self.operations.iter().all(|operation| {
                !operation.is_empty()
                    && operation.len() <= 192
                    && operation
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
        {
            return Err(BundleError::InvalidBundleManifest("operations"));
        }
        if !valid_flow_refs(&self.flows) {
            return Err(BundleError::InvalidBundleManifest("flows"));
        }
        if !valid_uploads(&self.uploads) {
            return Err(BundleError::InvalidBundleManifest("uploads"));
        }
        let mut locales = BTreeSet::new();
        if self.locales.len() > MAX_BUNDLE_LOCALES
            || !self.locales.iter().all(|locale| {
                !locale.is_empty()
                    && locale.len() <= 35
                    && locale
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && locales.insert(locale.to_ascii_lowercase())
            })
        {
            return Err(BundleError::InvalidBundleManifest("locales"));
        }
        Ok(())
    }

    /// [`Self::validate`], and the rules against the declaration and the
    /// plugin manifest: its id, bridge and exact list of journeys, operations that are
    /// user operations of the manifest and not transient, capabilities the
    /// manifest declares as `nativeCapabilities`, and declared journey references.
    pub fn validate_for(
        &self,
        decl: &WebBundleDecl,
        manifest: &PluginManifest,
    ) -> Result<(), BundleError> {
        self.validate()?;
        if self.id != decl.id {
            return Err(BundleError::DeclarationMismatch("id"));
        }
        if self.bridge != decl.bridge {
            return Err(BundleError::DeclarationMismatch("bridge"));
        }
        // A staff presentation receives only its authorized page model. All staff writes
        // stay in the console's audited action path, with its permission and MFA checks.
        if manifest
            .admin
            .as_ref()
            .is_some_and(|admin| admin.page_bundles.values().any(|id| id == &self.id))
            && !(self.operations.is_empty()
                && self.permissions.is_empty()
                && self.capabilities.is_empty()
                && self.flows.is_empty()
                && self.uploads.is_empty())
        {
            return Err(BundleError::InvalidBundleManifest(
                "staff pages cannot request app bridge permissions, operations, journeys or native capabilities",
            ));
        }
        let user_operations = manifest.user_operation_ids();
        for operation in &self.operations {
            if !user_operations.contains(operation) {
                return Err(BundleError::UndeclaredOperation(operation.clone()));
            }
            if manifest.operation(operation).is_some_and(|op| op.transient) {
                return Err(BundleError::TransientOperation(operation.clone()));
            }
        }
        for flow in &self.flows {
            if !manifest.declares_flow_target(flow.plugin_id.as_deref(), &flow.flow) {
                return Err(BundleError::UndeclaredFlow {
                    plugin_id: flow.plugin_id.clone(),
                    flow: flow.flow.clone(),
                });
            }
        }
        if self.flows != decl.flows {
            return Err(BundleError::DeclarationMismatch("flows"));
        }
        if self.uploads != decl.uploads {
            return Err(BundleError::DeclarationMismatch("uploads"));
        }
        if manifest.client_extensions.web_bundles.iter().any(|bundle| {
            bundle
                .uploads
                .iter()
                .any(|slot| self.operations.contains(&slot.read_operation))
        }) {
            return Err(BundleError::InvalidBundleManifest("upload operations"));
        }
        for capability in &self.capabilities {
            if !manifest
                .client_extensions
                .native_capabilities
                .contains(capability)
            {
                return Err(BundleError::UndeclaredCapability(
                    capability.name().to_owned(),
                ));
            }
        }
        Ok(())
    }
}
