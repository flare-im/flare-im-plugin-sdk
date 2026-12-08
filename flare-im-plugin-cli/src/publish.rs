//! `flare-plugin publish`: registers a package over the admin API the same way the console does —
//! stage the bytes at the URL the platform hands out, then register them by digest and size.
use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use flare_im_plugin_sdk_protocol::bundle::sha256_hex;
use flare_im_plugin_sdk_protocol::package::MAX_PACKAGE_BYTES;
use reqwest::blocking::{Client, RequestBuilder};
use reqwest::header::CONTENT_TYPE;
use serde_json::{Value, json};

const PREPARE_PATH: &str = "/admin/v1/plugins/packages/prepare-upload";
const PACKAGES_PATH: &str = "/admin/v1/plugins/packages";
/// The routes' own deadlines are 10 s and 30 s; this only bounds a stalled connection or upload.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// Returns the registered identity for the operator to read.
pub fn publish(file: &Path, url: &str, token: &str, reason: Option<&str>) -> Result<String> {
    let bytes = fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    if bytes.len() as u64 > MAX_PACKAGE_BYTES {
        bail!("{} exceeds {MAX_PACKAGE_BYTES} bytes", file.display());
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let reason = reason.map_or_else(|| format!("publish {name}"), str::to_owned);
    let reference = json!({ "sha256": sha256_hex(&bytes), "size_bytes": bytes.len() });
    let base = url.trim_end_matches('/');
    let client = Client::builder().timeout(UPLOAD_TIMEOUT).build()?;

    let staging = data(
        client
            .post(format!("{base}{PREPARE_PATH}"))
            .bearer_auth(token)
            .header(CONTENT_TYPE, "application/json")
            .body(reference.to_string()),
    )?;
    let target = staging["url"]
        .as_str()
        .context("the platform returned no upload URL")?;
    let mut upload = client.put(target).body(bytes);
    for (header, value) in staging["headers"].as_object().into_iter().flatten() {
        upload = upload.header(header, value.as_str().unwrap_or_default());
    }
    let staged = upload.send().context("uploading the package")?;
    if !staged.status().is_success() {
        bail!("the upload answered {}", staged.status());
    }

    let reply = data(
        client
            .post(format!("{base}{PACKAGES_PATH}"))
            .bearer_auth(token)
            .header("idempotency-key", uuid::Uuid::new_v4().to_string())
            .header("x-audit-reason", percent_encoded(&reason))
            .header(CONTENT_TYPE, "application/json")
            .body(reference.to_string()),
    )?;
    Ok(format!(
        "registered {} {} ({})\nIt stays unlisted until you publish the version in the console.",
        reply["plugin_id"].as_str().unwrap_or("?"),
        reply["plugin_version"].as_str().unwrap_or("?"),
        reply["manifest_digest"].as_str().unwrap_or("?"),
    ))
}

/// Sends an admin API call and returns its `data`.
fn data(request: RequestBuilder) -> Result<Value> {
    let response = request.send().context("calling the platform")?;
    let status = response.status();
    let endpoint = response.url().path().to_owned();
    let body = response.text()?;
    if !status.is_success() {
        bail!("{endpoint} answered {status}: {body}");
    }
    let reply: Value = serde_json::from_str(&body).context("reading the platform's reply")?;
    Ok(reply["data"].clone())
}

/// The `x-audit-reason` wire form: UTF-8 with everything but unreserved bytes escaped.
pub(crate) fn percent_encoded(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn a_reason_is_percent_encoded_as_utf8() {
        assert_eq!(
            percent_encoded("publish a-1.0.fpkg"),
            "publish%20a-1.0.fpkg"
        );
        assert_eq!(percent_encoded("上架"), "%E4%B8%8A%E6%9E%B6");
    }

    struct Seen {
        line: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl Seen {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        }
    }

    /// Answers the replies `script` writes for its own base URL, in order, one request per
    /// connection, and hands back what it saw.
    fn platform(
        script: impl FnOnce(&str) -> Vec<String>,
    ) -> (String, thread::JoinHandle<Vec<Seen>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let replies = script(&base);
        let server = thread::spawn(move || {
            replies
                .into_iter()
                .map(|reply| {
                    let (stream, _) = listener.accept().unwrap();
                    let mut reader = BufReader::new(stream);
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let mut headers = Vec::new();
                    loop {
                        let mut header = String::new();
                        reader.read_line(&mut header).unwrap();
                        let Some((key, value)) = header.trim_end().split_once(": ") else {
                            break;
                        };
                        headers.push((key.to_owned(), value.to_owned()));
                    }
                    let seen = Seen { line: line.trim_end().to_owned(), headers, body: Vec::new() };
                    let length = seen.header("content-length").map_or(0, |v| v.parse().unwrap());
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    write!(
                        reader.get_mut(),
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                        reply.len()
                    )
                    .unwrap();
                    Seen { body, ..seen }
                })
                .collect()
        });
        (base, server)
    }

    #[test]
    fn publish_stages_the_bytes_then_registers_them_by_digest() {
        let package = tempfile::NamedTempFile::new().unwrap();
        fs::write(package.path(), b"fpkg bytes").unwrap();
        let (base, server) = platform(|base| {
            vec![
                format!(
                    r#"{{"data":{{"url":"{base}/bucket/plugin-packages/x","headers":{{"content-type":"application/vnd.flare.fpkg"}}}}}}"#
                ),
                String::new(),
                r#"{"data":{"plugin_id":"plugin.poll","plugin_version":"1.0.0","manifest_digest":"sha256:ab"}}"#
                    .to_owned(),
            ]
        });

        let summary = publish(package.path(), &base, "pat", Some("上架")).unwrap();
        let [prepare, upload, register]: [Seen; 3] =
            server.join().unwrap().try_into().ok().unwrap();

        let reference = json!({ "sha256": sha256_hex(b"fpkg bytes"), "size_bytes": 10 });
        assert_eq!(prepare.line, format!("POST {PREPARE_PATH} HTTP/1.1"));
        assert_eq!(
            serde_json::from_slice::<Value>(&prepare.body).unwrap(),
            reference
        );
        assert_eq!(upload.line, "PUT /bucket/plugin-packages/x HTTP/1.1");
        assert_eq!(
            upload.header("content-type"),
            Some("application/vnd.flare.fpkg")
        );
        assert_eq!(
            upload.header("authorization"),
            None,
            "the staging URL gets no bearer token"
        );
        assert_eq!(upload.body, b"fpkg bytes");
        assert_eq!(register.line, format!("POST {PACKAGES_PATH} HTTP/1.1"));
        assert_eq!(
            serde_json::from_slice::<Value>(&register.body).unwrap(),
            reference
        );
        assert_eq!(
            register.header("x-audit-reason"),
            Some("%E4%B8%8A%E6%9E%B6")
        );
        assert!(register.header("idempotency-key").is_some());
        assert_eq!(register.header("authorization"), Some("Bearer pat"));
        assert!(summary.starts_with("registered plugin.poll 1.0.0 (sha256:ab)"));
    }
}
