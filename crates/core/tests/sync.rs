//! What a remote may receive (ARCHITECTURE section 5.5).

#[path = "sync/cleanup.rs"]
mod cleanup;
#[path = "sync/commits.rs"]
mod commits;
#[path = "sync/consent.rs"]
mod consent;
#[path = "sync/demand.rs"]
mod demand;
#[path = "sync/files.rs"]
mod files;
#[path = "sync/lineage.rs"]
mod lineage;
#[path = "sync/places.rs"]
mod places;
#[path = "sync/properties.rs"]
mod properties;
#[path = "sync/protocol.rs"]
mod protocol;
#[path = "sync/purge.rs"]
mod purge;
#[path = "sync/push.rs"]
mod push;
#[path = "sync/receive.rs"]
mod receive;
#[path = "sync/restore.rs"]
mod restore;
#[path = "sync/review.rs"]
mod review;
#[path = "sync/scenarios.rs"]
mod scenarios;
#[path = "sync/scrub.rs"]
mod scrub;
#[path = "sync/sharing.rs"]
mod sharing;
#[path = "sync/sign.rs"]
mod sign;
mod support;
#[path = "sync/transport/mod.rs"]
mod transport;
#[path = "sync/walk.rs"]
mod walk;
#[path = "sync/world.rs"]
mod world;
