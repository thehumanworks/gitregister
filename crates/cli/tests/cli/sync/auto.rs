//! The sync that nobody typed (ARCHITECTURE section 5.5, "Auto"; DECISIONS D103): what `pre-push` starts, and the further round
//! that every `sync` makes. The tests carry the promises of the model `verification/models/sharing/AutoSync.tla`.

mod failures;
mod markers;
mod orders;
mod waits;
mod world;

use self::world::{Push, follow, links_to, log_of, markers_of, person, sets_auto, without_key};
use super::signing::signer::{Says, Signer, no_directory};
use super::*;
