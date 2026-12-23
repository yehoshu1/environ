use environ_core::ShellId;

use super::posix::PosixAdapter;

pub static ADAPTER: PosixAdapter = PosixAdapter::new(ShellId::Bash, "bash", &["bash"], "bash");
