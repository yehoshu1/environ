//! Registry mapping each supported shell ID to its adapter implementation.

use environ_core::{ShellAdapter, ShellId};

use crate::adapters::{bash, csh, elvish, fish, ksh, nu, pwsh, sh, tcsh, xonsh, zsh};

pub fn adapter(shell: ShellId) -> &'static dyn ShellAdapter {
    match shell {
        ShellId::Bash => &bash::ADAPTER,
        ShellId::Zsh => &zsh::ADAPTER,
        ShellId::Fish => &fish::ADAPTER,
        ShellId::Sh => &sh::ADAPTER,
        ShellId::Ksh => &ksh::ADAPTER,
        ShellId::Tcsh => &tcsh::ADAPTER,
        ShellId::Csh => &csh::ADAPTER,
        ShellId::Pwsh => &pwsh::ADAPTER,
        ShellId::Nu => &nu::ADAPTER,
        ShellId::Elvish => &elvish::ADAPTER,
        ShellId::Xonsh => &xonsh::ADAPTER,
    }
}

/// All eleven v1.0 adapters in stable display order.
pub fn all_adapters() -> [&'static dyn ShellAdapter; 11] {
    ShellId::ALL.map(adapter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shell_id_has_an_adapter_with_matching_id() {
        for shell in ShellId::ALL {
            let adapter = adapter(shell);
            assert_eq!(adapter.id(), shell);
            assert!(!adapter.launch_binaries().is_empty());
            assert!(!adapter.display_name().is_empty());
        }
        assert_eq!(all_adapters().len(), 11);
    }
}
