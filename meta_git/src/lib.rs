//! Git operations shared by the Meta host and the Git plugin.
//! Workspace selection and command dispatch belong to the caller.

pub mod git;
pub mod gitdir;
pub mod inventory;
pub mod set_record;
pub mod ttl;
