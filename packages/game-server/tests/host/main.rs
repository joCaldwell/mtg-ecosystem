//! Host integration tests.
//! Children: support, transport, autopilot_policy, broker, lifecycle_and_reader, worker_support, worker_play, worker_durability, seats, plus adversarial suites.

#[allow(unused_imports)]
use mtg_server::{ENGINE_BUILD, SERVER_BUILD_ID, protocol};

mod auth_adversarial;
mod autopilot_policy;
mod broker;
mod lifecycle_and_reader;
mod protocol_adversarial;
mod recovery_parallel_adversarial;
mod resume_availability;
mod sdk_schema_export;
mod seats;
mod store_adversarial;
mod store_execution_adversarial;
mod support;
mod transport;
mod worker_durability;
mod worker_identity_adversarial;
mod worker_play;
mod worker_support;
