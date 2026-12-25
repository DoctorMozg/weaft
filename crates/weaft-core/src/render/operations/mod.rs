//! The opt-in template library: a per-target inventory and the functions bodies call.

mod inventory;
mod register;
mod site;

pub use inventory::Inventory;
pub(super) use register::register;
pub(super) use site::Caller;
