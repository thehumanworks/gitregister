//! What a remote may receive (ARCHITECTURE section 5.5).

#[path = "sync/cleanup.rs"]
mod cleanup;
#[path = "sync/commits.rs"]
mod commits;
#[path = "sync/consent.rs"]
mod consent;
#[path = "sync/lineage.rs"]
mod lineage;
#[path = "sync/properties.rs"]
mod properties;
#[path = "sync/push.rs"]
mod push;
#[path = "sync/scenarios.rs"]
mod scenarios;
#[path = "sync/sharing.rs"]
mod sharing;
mod support;
#[path = "sync/world.rs"]
mod world;
