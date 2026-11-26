//! Conversation facts from Core's resource bridge, read under the member's
//! own ticket. A conversation id, type or member list supplied by a client is
//! never trusted, and a denied read denies the operation.
use crate::{KitError, UserCaller};
use flare_im_plugin_host::{protocol::resource::*, resource::HostResourceClient};
use serde_json::Value;

#[tonic::async_trait]
pub trait Directory: Send + Sync {
    async fn read(&self, caller: &UserCaller, request: &ResourceRequest)
    -> Result<Value, KitError>;
}

/// No bridge configured: every membership check fails with
/// `HOST_RESOURCE_UNAVAILABLE`.
pub struct Unavailable;
#[tonic::async_trait]
impl Directory for Unavailable {
    async fn read(&self, _: &UserCaller, _: &ResourceRequest) -> Result<Value, KitError> {
        Err(KitError::ResourceUnavailable)
    }
}

/// Core's `PluginHostBridge` at an operator-fixed address.
pub struct HostDirectory(pub HostResourceClient);
#[tonic::async_trait]
impl Directory for HostDirectory {
    async fn read(
        &self,
        caller: &UserCaller,
        request: &ResourceRequest,
    ) -> Result<Value, KitError> {
        let invocation = caller
            .admission
            .as_ref()
            .ok_or(KitError::ResourceUnavailable)?;
        self.0
            .read(invocation, request)
            .await
            .map_err(|status| match status.code() {
                // Core and the business layer answer a non-member and a revoked or
                // undeclared capability with the same denial.
                tonic::Code::PermissionDenied | tonic::Code::NotFound => KitError::NotMember,
                _ => KitError::ResourceUnavailable,
            })
    }
}

/// `FLARE_PLUGIN_HOST_BRIDGE_URL`: the bridge client, or `None` when unset.
pub async fn bridge_from_env() -> Result<Option<HostResourceClient>, Box<dyn std::error::Error>> {
    match std::env::var("FLARE_PLUGIN_HOST_BRIDGE_URL") {
        Ok(url) => Ok(Some(HostResourceClient::connect(&url).await?)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(_) => Err("invalid FLARE_PLUGIN_HOST_BRIDGE_URL".into()),
    }
}

/// The caller's ticket is bound to `conversation_id` and the host confirms
/// the caller is (still) a member of it.
pub async fn require_member(
    directory: &dyn Directory,
    caller: &UserCaller,
    conversation_id: &str,
) -> Result<ConversationView, KitError> {
    match caller.conversation() {
        Some(bound) if bound == conversation_id => {}
        Some(_) => return Err(KitError::NotMember),
        None => return Err(KitError::Invalid),
    }
    bound_conversation(directory, caller).await
}

/// The conversation the caller's ticket is bound to, confirmed by the host.
pub async fn bound_conversation(
    directory: &dyn Directory,
    caller: &UserCaller,
) -> Result<ConversationView, KitError> {
    let bound = caller.conversation().ok_or(KitError::Invalid)?;
    let view: ConversationView = serde_json::from_value(
        directory
            .read(caller, &ResourceRequest::ConversationRead {})
            .await?,
    )
    .map_err(|_| KitError::ResourceUnavailable)?;
    if view.conversation_id != bound {
        return Err(KitError::NotMember);
    }
    Ok(view)
}

/// The IM Server's group member read (served by its group service through
/// Core's resource authority registry): `params {"userId"}`, answered with a
/// [`GroupMemberView`] for the group of the bound group conversation.
pub const GROUP_MEMBER_READ: &str = "im.group.member.read";

/// The answer to [`GROUP_MEMBER_READ`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupMemberView {
    pub group_id: String,
    pub user_id: String,
    pub roles: Vec<i32>,
    pub muted: bool,
}

/// The [`GROUP_MEMBER_READ`] request for `user`.
pub fn group_member_read(user: &str) -> ResourceRequest {
    let capability = ResourceCapability::new(GROUP_MEMBER_READ).expect("a valid resource id");
    ResourceRequest::Resource(ResourceRead {
        capability,
        params: serde_json::Map::from_iter([("userId".into(), Value::from(user))]),
    })
}

/// The user a [`GROUP_MEMBER_READ`] request asks about, for test doubles of a
/// [`Directory`].
pub fn group_member_user(request: &ResourceRequest) -> Option<&str> {
    match request {
        ResourceRequest::Resource(read) if read.capability.as_str() == GROUP_MEMBER_READ => {
            read.params.get("userId").and_then(Value::as_str)
        }
        _ => None,
    }
}

/// `user`'s roles in the group of the caller's (group) conversation, from the
/// IM Server ([`GROUP_MEMBER_READ`]). `None` when it does not confirm a
/// membership; an unreachable bridge is an error, never "no role".
pub async fn group_roles(
    directory: &dyn Directory,
    caller: &UserCaller,
    user: &str,
) -> Result<Option<Vec<i32>>, KitError> {
    match directory.read(caller, &group_member_read(user)).await {
        Ok(value) => Ok(serde_json::from_value::<GroupMemberView>(value)
            .ok()
            .filter(|member| member.user_id == user)
            .map(|member| member.roles)),
        Err(KitError::NotMember) => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_group_member_read_round_trips_its_user() {
        let request = group_member_read("u1");
        assert_eq!(request.capability().id(), GROUP_MEMBER_READ);
        request.validate().unwrap();
        assert_eq!(group_member_user(&request), Some("u1"));
        assert_eq!(
            group_member_user(&ResourceRequest::ConversationRead {}),
            None
        );
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            serde_json::json!({"capability": GROUP_MEMBER_READ, "params": {"userId": "u1"}})
        );
    }
}
