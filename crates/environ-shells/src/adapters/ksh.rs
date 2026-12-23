use environ_core::ShellId;

use super::posix::PosixAdapter;

pub static ADAPTER: PosixAdapter =
    PosixAdapter::new(ShellId::Ksh, "ksh", &["ksh", "ksh93", "mksh"], "ksh");
