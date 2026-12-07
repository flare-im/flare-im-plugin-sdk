//! `ExtensionPluginService.Call` shared by the business plugins: the payload limit,
//! the ticket the operation requires (a platform system ticket for lifecycle
//! operations, a staff ticket for console operations, a user ticket for the
//! rest) and the response mapping. A plugin implements [`PluginCalls`] with
//! its dispatch to the command and query handlers and wires the gRPC trait
//! with [`extension_plugin!`](crate::extension_plugin).
use crate::{
    KitError, Rejection, StaffCaller, UserCaller, error::respond, host::PluginRuntimeHost,
};
use flare_im_plugin_runtime::VerifiedPluginSystem;
use serde_json::Value;
use tonic::{Request, Response, Status};

#[doc(hidden)]
pub use flare_im_core_protocol_grpc::capability::{
    GenericRequest, GenericResponse, extension_plugin_service_server::ExtensionPluginService,
};
#[doc(hidden)]
pub use {sqlx, tonic};

/// Largest accepted call payload unless the plugin sets its own.
pub const MAX_PAYLOAD_BYTES: usize = 16 * 1024;

#[tonic::async_trait]
pub trait PluginCalls: Send + Sync + 'static {
    type Error: Rejection + From<KitError> + Send;
    /// Names the plugin in the payload limit status.
    const NAME: &'static str;
    const MAX_PAYLOAD_BYTES: usize = MAX_PAYLOAD_BYTES;
    /// Operations that take a staff ticket.
    const ADMIN_OPERATIONS: &'static [&'static str];
    /// Operations that take a platform system ticket.
    const SYSTEM_OPERATIONS: &'static [&'static str] = &[];

    fn runtime(&self) -> &PluginRuntimeHost;
    /// A member operation with its JSON payload.
    async fn member(
        &self,
        caller: &UserCaller,
        operation: &str,
        payload: &[u8],
    ) -> Result<Value, Self::Error>;
    /// A console operation with its JSON payload.
    async fn staff(
        &self,
        staff: &StaffCaller,
        operation: &str,
        payload: &[u8],
    ) -> Result<Value, Self::Error>;
    /// A lifecycle operation with its JSON payload; the host already matched
    /// the ticket's entity and reason against the input.
    async fn system(
        &self,
        _system: &VerifiedPluginSystem,
        _payload: &[u8],
    ) -> Result<Value, Self::Error> {
        Err(KitError::Invalid.into())
    }
}

/// Verify the ticket the operation requires and dispatch. A staff ticket
/// never reaches a member operation and a user ticket never a console one.
pub async fn call<P: PluginCalls>(
    plugin: &P,
    request: Request<GenericRequest>,
) -> Result<Response<GenericResponse>, Status> {
    let body = request.get_ref();
    let payload = body
        .payload
        .as_ref()
        .map(|p| p.value.as_slice())
        .unwrap_or(b"{}");
    if payload.len() > P::MAX_PAYLOAD_BYTES {
        return Err(Status::resource_exhausted(format!(
            "{} payload limit",
            P::NAME
        )));
    }
    let operation = body.operation.as_str();
    let outcome = if P::SYSTEM_OPERATIONS.contains(&operation) {
        let system =
            flare_im_plugin_runtime::verify_system_call(&request, plugin.runtime()).await?;
        plugin.system(&system, payload).await
    } else if P::ADMIN_OPERATIONS.contains(&operation) {
        let staff = flare_im_plugin_runtime::verify_staff_call(&request, plugin.runtime()).await?;
        match StaffCaller::admitted(staff) {
            Ok(staff) => plugin.staff(&staff, operation, payload).await,
            Err(error) => Err(error.into()),
        }
    } else {
        let user = flare_im_plugin_runtime::verify_user_call(&request, plugin.runtime()).await?;
        match UserCaller::admitted(user) {
            Ok(caller) => plugin.member(&caller, operation, payload).await,
            Err(error) => Err(error.into()),
        }
    };
    respond(&body.request_id, outcome)
}

/// Implement `ExtensionPlugin` for a [`PluginCalls`] type.
#[macro_export]
macro_rules! extension_plugin {
    ($service:ty) => {
        #[$crate::dispatch::tonic::async_trait]
        impl $crate::dispatch::ExtensionPluginService for $service {
            async fn call(
                &self,
                request: $crate::dispatch::tonic::Request<$crate::dispatch::GenericRequest>,
            ) -> ::std::result::Result<
                $crate::dispatch::tonic::Response<$crate::dispatch::GenericResponse>,
                $crate::dispatch::tonic::Status,
            > {
                $crate::dispatch::call(self, request).await
            }
        }
    };
}
