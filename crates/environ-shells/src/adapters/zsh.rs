use environ_core::ShellId;

use super::posix::PosixAdapter;

pub static ADAPTER: PosixAdapter = PosixAdapter::new(ShellId::Zsh, "zsh", &["zsh"], "zsh");
