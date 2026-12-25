//! The opt-in template library: the checked functions that bodies call.

mod register;
mod site;

pub(super) use register::register;
pub(super) use site::Caller;
