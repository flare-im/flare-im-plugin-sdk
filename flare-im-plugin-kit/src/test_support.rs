//! Test substitutes for the platform services used by a plugin.
use crate::grpc::capability::GenericRequest;
use crate::host::service::ServiceChannelPort;
use crate::membership::Directory;
use crate::protocol::{invocation::*, resource::ResourceRequest};
use crate::{KitError, UserCaller};
use serde_json::Value;
use std::collections::BTreeMap;
use tonic::Request;
use tonic::transport::{Channel, Endpoint};
use uuid::Uuid;

mod postgres;
pub use postgres::{ADMIN_URL, ScratchDatabase, TestDatabase};

/// Route a service integration test to its explicitly registered gRPC endpoint.
pub struct ServiceChannelFixture {
    authority: String,
    channel: Channel,
}

impl ServiceChannelFixture {
    pub fn new(authority: String) -> Result<Self, tonic::transport::Error> {
        let channel = Endpoint::from_shared(authority.clone())?.connect_lazy();
        Ok(Self { authority, channel })
    }
}

impl ServiceChannelPort for ServiceChannelFixture {
    fn channel(&self, authority: &str) -> Result<Channel, String> {
        if authority == self.authority {
            Ok(self.channel.clone())
        } else {
            Err("no fixture channel for this authority".into())
        }
    }
}

/// Return a fixed resource response for a caller and request, or deny it.
#[derive(Default)]
pub struct FakeDirectory {
    responses: BTreeMap<(String, String, String), Value>,
}

impl FakeDirectory {
    pub fn allow(
        &mut self,
        caller: &UserCaller,
        request: &ResourceRequest,
        response: Value,
    ) -> Result<(), KitError> {
        self.responses.insert(Self::key(caller, request)?, response);
        Ok(())
    }

    fn key(
        caller: &UserCaller,
        request: &ResourceRequest,
    ) -> Result<(String, String, String), KitError> {
        let principal = serde_json::to_string(&(caller.user(), caller.conversation()))
            .map_err(|_| KitError::Invalid)?;
        let resource = serde_json::to_string(request).map_err(|_| KitError::Invalid)?;
        Ok((caller.app().into(), principal, resource))
    }
}

#[tonic::async_trait]
impl Directory for FakeDirectory {
    async fn read(
        &self,
        caller: &UserCaller,
        request: &ResourceRequest,
    ) -> Result<Value, KitError> {
        self.responses
            .get(&Self::key(caller, request)?)
            .cloned()
            .ok_or(KitError::NotMember)
    }
}

/// Sign a real invocation; install the fixture signer's public key in the host.
pub struct InvocationFixture(pub PluginCallSigner);

impl InvocationFixture {
    pub fn user(&self, mut claims: PluginCallClaims, input: &Value, now_ms: i64) -> FixtureResult {
        claims.jti = Uuid::new_v4().to_string();
        claims.input_sha256 = input_sha256(input)?;
        request(
            &claims.operation,
            &claims.request_id,
            input,
            self.0.sign(&claims, now_ms)?,
        )
    }

    pub fn staff(
        &self,
        mut claims: PluginStaffCallClaims,
        input: &Value,
        now_ms: i64,
    ) -> FixtureResult {
        claims.jti = Uuid::new_v4().to_string();
        claims.input_sha256 = input_sha256(input)?;
        request(
            &claims.operation,
            &claims.request_id,
            input,
            self.0.sign_staff(&claims, now_ms)?,
        )
    }

    pub fn system(
        &self,
        mut claims: PluginSystemCallClaims,
        input: &Value,
        now_ms: i64,
    ) -> FixtureResult {
        claims.jti = Uuid::new_v4().to_string();
        claims.input_sha256 = input_sha256(input)?;
        request(
            &claims.operation,
            &claims.request_id,
            input,
            self.0.sign_system(&claims, now_ms)?,
        )
    }
}

type FixtureResult = Result<Request<GenericRequest>, crate::boot::BoxError>;

fn request(operation: &str, request_id: &str, input: &Value, ticket: String) -> FixtureResult {
    let mut request = Request::new(GenericRequest {
        operation: operation.into(),
        request_id: request_id.into(),
        payload: Some(prost_types::Any {
            type_url: "type.googleapis.com/flare.capability.v1.PayloadJson".into(),
            value: serde_json::to_vec(input)?,
        }),
        ..Default::default()
    });
    let mut header = tonic::metadata::MetadataValue::try_from(ticket)?;
    header.set_sensitive(true);
    request.metadata_mut().insert(PLUGIN_CALL_HEADER, header);
    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn service_channel_fixture_only_resolves_its_registered_authority() {
        let fixture = ServiceChannelFixture::new("http://127.0.0.1:1".into()).unwrap();
        assert!(fixture.channel("http://127.0.0.1:1").is_ok());
        assert!(fixture.channel("http://127.0.0.1:2").is_err());
    }

    #[tokio::test]
    async fn fake_directory_uses_ticket_scope() {
        let caller = UserCaller::unverified("app", "user", Some("group"), "request", json!({}));
        let other = UserCaller::unverified("other", "user", Some("group"), "request", json!({}));
        let request = ResourceRequest::ConversationRead {};
        let response = json!({"conversationId":"group"});
        let mut directory = FakeDirectory::default();
        directory
            .allow(&caller, &request, response.clone())
            .unwrap();
        assert_eq!(directory.read(&caller, &request).await.unwrap(), response);
        assert!(matches!(
            directory.read(&other, &request).await,
            Err(KitError::NotMember)
        ));
    }

    #[test]
    fn signed_fixture_binds_the_payload_and_issues_a_fresh_jti() {
        let signer = PluginCallSigner::new("test".into(), [7; 32]).unwrap();
        let mut verifier = PluginCallVerifier::default();
        verifier.insert("test".into(), signer.public_key()).unwrap();
        let fixture = InvocationFixture(signer);
        let now = 100_000;
        let claims = PluginCallClaims {
            app_id: "app".into(),
            plugin_id: "plugin.orders".into(),
            plugin_version: "1.0.0".into(),
            manifest_digest: format!("sha256:{}", "1".repeat(64)),
            deployment_id: "dev".into(),
            grant_id: "grant".into(),
            grant_revision: 1,
            configuration_digest: input_sha256(&json!({})).unwrap(),
            actor_id: "alice".into(),
            operation: "plugin.orders.create".into(),
            request_id: "request".into(),
            jti: String::new(),
            input_sha256: String::new(),
            conversation_id: None,
            issued_at_ms: now,
            expires_at_ms: now + 1000,
        };
        let input = json!({"commandId":"c1", "count":1});
        let verified = |claims| {
            let call = fixture.user(claims, &input, now).unwrap();
            let token = call
                .metadata()
                .get(PLUGIN_CALL_HEADER)
                .unwrap()
                .to_str()
                .unwrap();
            verifier.verify(token, now).unwrap()
        };
        let first = verified(claims.clone());
        let retry = verified(claims);
        assert_ne!(first.jti, retry.jti);
        assert!(first.matches_input(&input).is_ok());
        assert!(
            first
                .matches_input(&json!({"commandId":"c1", "count":2}))
                .is_err()
        );
    }
}
