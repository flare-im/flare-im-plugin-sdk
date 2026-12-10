use super::*;

pub const DEFAULT_HTTP_BODY_BYTES: u32 = 64 * 1024;
pub const MAX_HTTP_BODY_BYTES: u32 = 1024 * 1024;
pub const MAX_HTTP_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_HTTP_PATH_BYTES: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
}

impl HttpMethod {
    pub fn parse(method: &str) -> Option<Self> {
        Some(match method {
            "GET" => Self::Get,
            "HEAD" => Self::Head,
            "POST" => Self::Post,
            "PUT" => Self::Put,
            "PATCH" => Self::Patch,
            "DELETE" => Self::Delete,
            _ => return None,
        })
    }

    pub fn is_query(self) -> bool {
        matches!(self, Self::Get | Self::Head)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum HttpAudience {
    #[default]
    User,
    Staff,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HttpBinding {
    pub method: HttpMethod,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = MAX_HTTP_BODY_BYTES))]
    pub max_body_bytes: Option<u32>,
    #[serde(default)]
    pub audience: HttpAudience,
}

impl HttpBinding {
    pub fn body_limit(&self) -> usize {
        self.max_body_bytes.unwrap_or(DEFAULT_HTTP_BODY_BYTES) as usize
    }

    /// Matches a concrete path and decodes its parameters exactly once.
    pub fn path_params(&self, path: &str) -> Option<serde_json::Map<String, Value>> {
        let template = segments(&self.path)?;
        let actual = concrete_segments(path)?;
        if template.len() != actual.len() {
            return None;
        }
        let mut params = serde_json::Map::new();
        for (expected, value) in template.into_iter().zip(actual) {
            if let Some(name) = parameter(expected) {
                params.insert(name.to_owned(), Value::String(value));
            } else if !literal(expected) || expected != value {
                return None;
            }
        }
        Some(params)
    }

    fn validate(&self, input: &Value) -> Result<()> {
        let parts = segments(&self.path)
            .filter(|parts| {
                parts
                    .iter()
                    .all(|part| literal(part) || parameter(part).is_some())
            })
            .ok_or_else(|| ProtocolError::InvalidManifest {
                field: "operations.http.path".into(),
                reason: "expected lowercase literal segments and lowerCamelCase path parameters".into(),
            })?;
        let mut names = BTreeSet::new();
        for part in parts.into_iter().filter_map(parameter) {
            ensure(
                names.insert(part),
                "operations.http.path",
                "duplicate path parameter",
            )?;
            ensure(
                required_string(input, part),
                "operations.http.path",
                "path parameter must name a required string in inputSchema",
            )?;
        }
        ensure(
            self.max_body_bytes
                .is_none_or(|value| (1..=MAX_HTTP_BODY_BYTES).contains(&value)),
            "operations.http.maxBodyBytes",
            "out of range",
        )
    }

    fn overlaps(&self, other: &Self) -> bool {
        let (Some(a), Some(b)) = (segments(&self.path), segments(&other.path)) else {
            return false;
        };
        self.method == other.method
            && a.len() == b.len()
            && a.into_iter()
                .zip(b)
                .all(|(a, b)| a == b || parameter(a).is_some() || parameter(b).is_some())
    }
}

impl PluginOperation {
    pub fn is_query(&self) -> bool {
        self.http
            .as_ref()
            .is_some_and(|binding| binding.method.is_query())
    }

    pub fn is_command(&self) -> bool {
        self.http
            .as_ref()
            .is_some_and(|binding| !binding.method.is_query())
    }
}

impl PluginManifest {
    pub(super) fn validate_http(&self, internal: &BTreeSet<String>) -> Result<()> {
        let staff = self.admin_operations();
        let mut routes: Vec<&HttpBinding> = Vec::new();
        for cap in &self.capabilities {
            for operation in &cap.operations {
                let id = format!("{}.{}", cap.id, operation.id);
                if internal.contains(&id) {
                    ensure(
                        operation.http.is_none(),
                        "operations.http",
                        "internal operation cannot have an HTTP binding",
                    )?;
                    continue;
                }
                let binding =
                    operation
                        .http
                        .as_ref()
                        .ok_or_else(|| ProtocolError::InvalidManifest {
                            field: "operations.http".into(),
                            reason: format!("missing HTTP binding for {id}"),
                        })?;
                ensure(
                    (binding.audience == HttpAudience::Staff) == staff.contains(&id),
                    "operations.http.audience",
                    "staff routes require the matching admin operation and permission",
                )?;
                binding.validate(&operation.input_schema)?;
                ensure(
                    !routes.iter().any(|route| route.overlaps(binding)),
                    "operations.http.path",
                    "duplicate or overlapping HTTP routes",
                )?;
                routes.push(binding);
            }
        }
        let prefix = format!("{}.", self.plugin_id);
        let mut codes = BTreeSet::new();
        ensure(self.errors.len() <= 256, "errors", "too many error codes")?;
        for error in &self.errors {
            ensure(
                error.code.len() <= 192
                    && error
                        .code
                        .strip_prefix(&prefix)
                        .is_some_and(|suffix| suffix.split('.').all(snake_case))
                    && codes.insert(&error.code),
                "errors.code",
                "expected unique <pluginId>.<snake_case> error code",
            )?;
            ensure(
                (400..=599).contains(&error.status),
                "errors.status",
                "expected HTTP status 400..599",
            )?;
            ensure(
                !error.messages.is_empty(),
                "errors.messages",
                "at least one locale is required",
            )?;
            localized(&error.messages, 512, "errors.messages")?;
            let mut locales = BTreeSet::new();
            ensure(
                error.messages.keys().all(|locale| {
                    let mut parts = locale.split('-');
                    let language = parts.next().unwrap_or_default();
                    (2..=8).contains(&language.len())
                        && language.bytes().all(|byte| byte.is_ascii_alphabetic())
                        && parts.all(|part| {
                            (1..=8).contains(&part.len())
                                && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
                        })
                        && locales.insert(locale.to_ascii_lowercase())
                }),
                "errors.messages",
                "expected distinct language tags",
            )?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginErrorDeclaration {
    pub code: String,
    #[schemars(range(min = 400, max = 599))]
    pub status: u16,
    pub messages: BTreeMap<String, String>,
    pub retryable: bool,
}

/// Defines one wire spelling for serialized operation rejections and manifest declarations.
#[macro_export]
macro_rules! plugin_error_codes {
    ($name:ident { $($variant:ident => $code:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
        pub enum $name {
            $(#[serde(rename = $code)] $variant,)+
        }

        impl $name {
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $code,)+ }
            }
        }
    };
}

impl PluginErrorDeclaration {
    /// Resolve an exact locale, then its language, then any declared message.
    pub fn message(&self, locale: &str) -> Option<&str> {
        localized_text(&self.messages, locale)
            .or_else(|| self.messages.values().next().map(String::as_str))
    }
}

fn required_string(root: &Value, field: &str) -> bool {
    resolve_local(root, root).is_some_and(|object| {
        object
            .get("required")
            .and_then(Value::as_array)
            .is_some_and(|fields| fields.iter().any(|name| name.as_str() == Some(field)))
            && object
                .get("properties")
                .and_then(|properties| properties.get(field))
                .and_then(|schema| resolve_local(root, schema))
                .and_then(|schema| schema.get("type"))
                .and_then(Value::as_str)
                == Some("string")
    })
}

fn resolve_local<'a>(root: &'a Value, mut schema: &'a Value) -> Option<&'a Value> {
    for _ in 0..32 {
        match schema.get("$ref") {
            Some(reference) => schema = root.pointer(reference.as_str()?.strip_prefix('#')?)?,
            None => return Some(schema),
        }
    }
    None
}

fn literal(part: &str) -> bool {
    !part.is_empty()
        && part
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn snake_case(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name.split('_').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

fn parameter(part: &str) -> Option<&str> {
    part.strip_prefix('{')?
        .strip_suffix('}')
        .filter(|name| {
            name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                && name.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

fn segments(path: &str) -> Option<Vec<&str>> {
    let rest = path.strip_prefix('/')?;
    if path.len() > MAX_HTTP_PATH_BYTES {
        return None;
    }
    if rest.is_empty() {
        return Some(Vec::new());
    }
    let parts: Vec<_> = rest.split('/').collect();
    (!parts.contains(&"")).then_some(parts)
}

pub(crate) fn concrete_segments(path: &str) -> Option<Vec<String>> {
    let decoded: Vec<_> = segments(path)?
        .into_iter()
        .map(decode_segment)
        .collect::<Option<_>>()?;
    (!decoded.first().is_some_and(|segment| segment == "_flare")).then_some(decoded)
}

fn decode_segment(part: &str) -> Option<String> {
    let mut bytes = part.bytes();
    let mut decoded = Vec::new();
    while let Some(byte) = bytes.next() {
        decoded.push(match byte {
            b'%' => {
                let high = char::from(bytes.next()?).to_digit(16)?;
                let low = char::from(bytes.next()?).to_digit(16)?;
                u8::try_from(high * 16 + low).ok()?
            }
            byte if byte.is_ascii_alphanumeric() || b"-._~!'()*".contains(&byte) => byte,
            _ => return None,
        });
    }
    let decoded = String::from_utf8(decoded).ok()?;
    (!matches!(decoded.as_str(), "." | "..")
        && !decoded
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\')))
    .then_some(decoded)
}
