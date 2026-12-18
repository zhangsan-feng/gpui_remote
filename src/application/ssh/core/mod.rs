mod command_history;
mod host_info;
mod key;
mod pty;
mod service;
mod ssh;

use pty::{TerminalRuntime, disconnect, new_runtime};
pub(crate) use service::SshApplication;
use ssh::run_ssh_session;
