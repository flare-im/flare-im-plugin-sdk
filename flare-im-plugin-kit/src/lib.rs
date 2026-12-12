//! The shared server skeleton of the Flare business plugins and metaservices
//! (ai, announcement, checkin, poll, redpacket, schedule, solitaire, task,
//! wallet, mission, realname and call): the common part of the fixed plugin
//! server skeleton. A plugin keeps its domain, use cases and repositories; the
//! kit provides the rest, built on `flare-im-plugin-runtime`:
//!
//! - [`config`]: the plugin's configuration tree (deployment identity and its own section);
//! - [`boot`]: runtime host from the deployment settings, the release check
//!   against the signed manifest, bounded serving and background workers;
//! - [`database`]: the pool bound to the plugin's schema with statement and
//!   lock timeouts, and the database clock;
//! - [`migration`]: reviewed schema steps applied by the schema owner, the
//!   runtime role's grants and the startup version check;
//! - [`commands`]: idempotent commands by `commandId` (or Core's request id);
//! - [`outbox`] and [`events`]: audit events to NATS JetStream, or off;
//! - [`caller`] and [`membership`]: verified user and staff callers, the
//!   ticket-bound conversation confirmed with `im.conversation.read`, group
//!   roles from `im.group.member.read`;
//! - [`entity_state`]: shared state in call results, staged in the business
//!   transaction and published with the runtime credential;
//! - [`error`]: definite rejection codes, the `GenericResponse` and
//!   [`plugin_error!`] for the plugin's `Error` and `Result`;
//! - [`dispatch`]: `ExtensionPluginService.Call` with the ticket each operation
//!   requires ([`extension_plugin!`]);
//! - [`migration::run_cli`]: `<program> migrate apply|status`, the schema owner's command in the
//!   plugin's one program ([`migration::requested`]);
//! - [`process`]: the `main.rs` wiring of a member plugin process.
//!
//! A plugin depends on this crate alone and reaches the rest of Flare through it:
//! [`host`] (the plugin runtime), [`grpc`] (Core's gRPC services), [`runtime`]
//! (the server runtime) and [`protocol`] (manifests, grants and lifecycle contracts).
//!
//! Every plugin owns one PostgreSQL schema holding the host's application state
//! table, the kit's tables ([`migration::KIT_SQL`]) and its own.
pub mod boot;
pub mod caller;
pub mod commands;
pub mod config;
pub mod database;
pub mod dispatch;
pub mod entity_state;
pub mod error;
pub mod events;
pub mod http;
pub mod membership;
pub mod migration;
#[cfg(feature = "object-staging")]
pub mod object_staging;
pub mod outbox;
pub mod process;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

pub use caller::{PluginAdminScope, StaffCaller, UserCaller};
pub use error::{KitError, KitRefusal, PluginError, Rejection};
pub use flare_im_core_protocol_grpc as grpc;
pub use flare_im_plugin_runtime as host;
pub use flare_im_plugin_sdk_macros::{PathParams, api};
pub use flare_im_plugin_sdk_protocol as protocol;
pub use flare_im_server_runtime as runtime;
pub use http::{Json, Path, Query, Staff, System, User};

#[doc(hidden)]
pub mod __private {
    pub use {schemars, serde_json, tonic};
}
