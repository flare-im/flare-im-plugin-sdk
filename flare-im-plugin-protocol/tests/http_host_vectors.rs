use flare_im_plugin_sdk_protocol::{bridge::PluginHttpParams, manifest::HttpBinding};
use serde_json::{Value, from_str, from_value, to_value};

#[test]
fn host_http_input_matches_the_shared_vectors() {
    let vectors: Value = from_str(include_str!("fixtures/http-host-input.json")).unwrap();
    let binding: HttpBinding = from_value(vectors["binding"].clone()).unwrap();
    for case in vectors["cases"].as_array().unwrap() {
        let params: PluginHttpParams = from_value(case["params"].clone()).unwrap();
        match params.input_for(&binding) {
            Ok(input) => assert_eq!(Value::Object(input), case["input"]),
            Err(error) => assert_eq!(to_value(error).unwrap(), case["error"]),
        }
    }
}
