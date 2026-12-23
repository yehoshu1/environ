use environ_core::ShellId;

use super::posix::PosixAdapter;

pub static ADAPTER: PosixAdapter =
    PosixAdapter::new(ShellId::Sh, "sh / dash", &["sh", "dash"], "sh");
