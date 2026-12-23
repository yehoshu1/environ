//! Catalog of common environment variables shown as editor suggestions.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownVariable {
    pub name: &'static str,
    pub description: &'static str,
    pub example: &'static str,
}

pub const KNOWN_VARIABLES: &[KnownVariable] = &[
    KnownVariable {
        name: "EDITOR",
        description: "Default editor for terminal programs",
        example: "nvim",
    },
    KnownVariable {
        name: "VISUAL",
        description: "Preferred full-screen editor",
        example: "code --wait",
    },
    KnownVariable {
        name: "PAGER",
        description: "Default pager for man and CLI tools",
        example: "less -FRX",
    },
    KnownVariable {
        name: "LANG",
        description: "Default locale",
        example: "en_US.UTF-8",
    },
    KnownVariable {
        name: "LC_ALL",
        description: "Override locale for all categories",
        example: "en_US.UTF-8",
    },
    KnownVariable {
        name: "TZ",
        description: "Default time zone",
        example: "Europe/London",
    },
    KnownVariable {
        name: "PATH",
        description: "Executable search path (use Prepend or Append)",
        example: "~/.local/bin",
    },
    KnownVariable {
        name: "MANPATH",
        description: "Manual page search path",
        example: "~/.local/share/man",
    },
    KnownVariable {
        name: "XDG_CONFIG_HOME",
        description: "Base directory for user configuration",
        example: "~/.config",
    },
    KnownVariable {
        name: "XDG_DATA_HOME",
        description: "Base directory for user data",
        example: "~/.local/share",
    },
    KnownVariable {
        name: "XDG_CACHE_HOME",
        description: "Base directory for user caches",
        example: "~/.cache",
    },
    KnownVariable {
        name: "XDG_STATE_HOME",
        description: "Base directory for user state",
        example: "~/.local/state",
    },
    KnownVariable {
        name: "XDG_DATA_DIRS",
        description: "System data search path",
        example: "/usr/local/share",
    },
    KnownVariable {
        name: "JAVA_HOME",
        description: "JDK installation directory",
        example: "/usr/lib/jvm/default",
    },
    KnownVariable {
        name: "CARGO_HOME",
        description: "Cargo home directory",
        example: "~/.cargo",
    },
    KnownVariable {
        name: "RUSTUP_HOME",
        description: "rustup toolchain directory",
        example: "~/.rustup",
    },
    KnownVariable {
        name: "GOPATH",
        description: "Go workspace directory",
        example: "~/go",
    },
    KnownVariable {
        name: "GOROOT",
        description: "Go installation directory",
        example: "/usr/local/go",
    },
    KnownVariable {
        name: "NODE_OPTIONS",
        description: "Default options for Node.js",
        example: "--max-old-space-size=4096",
    },
    KnownVariable {
        name: "NVM_DIR",
        description: "Node Version Manager directory",
        example: "~/.nvm",
    },
    KnownVariable {
        name: "PYTHONPATH",
        description: "Additional Python module search path",
        example: "~/src/py",
    },
    KnownVariable {
        name: "VIRTUAL_ENV_DISABLE_PROMPT",
        description: "Hide the virtualenv prompt prefix",
        example: "1",
    },
    KnownVariable {
        name: "DOCKER_HOST",
        description: "Docker daemon socket or URL",
        example: "unix:///run/user/1000/docker.sock",
    },
    KnownVariable {
        name: "SSH_AUTH_SOCK",
        description: "SSH agent socket path",
        example: "/run/user/1000/ssh-agent.sock",
    },
    KnownVariable {
        name: "GPG_TTY",
        description: "Terminal for GPG pinentry",
        example: "$(tty)",
    },
    KnownVariable {
        name: "LESS",
        description: "Default options for less",
        example: "-FRX",
    },
    KnownVariable {
        name: "HISTFILE",
        description: "Shell history file (shell-specific)",
        example: "~/.bash_history",
    },
    KnownVariable {
        name: "BROWSER",
        description: "Default web browser command",
        example: "firefox",
    },
    KnownVariable {
        name: "TERMINAL",
        description: "Preferred terminal emulator",
        example: "konsole",
    },
    KnownVariable {
        name: "NO_COLOR",
        description: "Disable ANSI color output when set",
        example: "1",
    },
    KnownVariable {
        name: "CLICOLOR",
        description: "Enable colorized CLI output",
        example: "1",
    },
];

pub fn suggestions(prefix: &str) -> Vec<&'static KnownVariable> {
    let needle = prefix.trim().to_ascii_uppercase();
    KNOWN_VARIABLES
        .iter()
        .filter(|v| needle.is_empty() || v.name.starts_with(&needle) || v.name.contains(&needle))
        .collect()
}

pub fn find(name: &str) -> Option<&'static KnownVariable> {
    KNOWN_VARIABLES.iter().find(|v| v.name == name)
}
