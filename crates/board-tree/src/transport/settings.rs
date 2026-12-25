//! How git reaches a remote: the ssh command and whether maintenance
//! follows a fetch, as the repository's config says.

use crate::git::Repository;

/// Whether git's auto-maintenance runs after a fetch, as the repository's
/// `maintenance.auto` says. It is on unless set to false.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Maintenance {
    Auto,
    Off,
}

/// How git reaches a remote over ssh, as `GIT_SSH_COMMAND` gives it: the
/// owner's command with `-o BatchMode=yes` added, so ssh asks for no
/// passphrase or host key. git runs in a process group of its own, where a
/// prompt would stop it until the deadline, so a sync that needs one fails
/// at once instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ssh(pub(crate) String);

impl Repository {
    /// Whether a fetch here starts git's auto-maintenance afterwards.
    pub(crate) fn maintenance(&self) -> Maintenance {
        match self.git().config_snapshot().boolean("maintenance.auto") {
            Some(false) => Maintenance::Off,
            _ => Maintenance::Auto,
        }
    }

    /// The ssh command git would run, as git chooses it: `GIT_SSH_COMMAND`
    /// or `core.sshCommand`, then `GIT_SSH`, then `ssh`, with `BatchMode`
    /// added unless `ssh.variant`, or the program's name, says it is not
    /// OpenSSH. gix reads the variables through git's config, as git does.
    pub(crate) fn ssh(&self) -> Ssh {
        let config = self.git().config_snapshot();
        let shell = |key: &str| config.string(key).map(|value| value.to_string());
        let command = (shell("core.sshCommand").filter(|command| !command.is_empty()))
            .or_else(|| {
                shell("gitoxide.ssh.commandWithoutShellFallback")
                    .filter(|program| !program.is_empty())
                    .map(|program| format!("'{}'", program.replace('\'', "'\\''")))
            })
            .unwrap_or_else(|| "ssh".to_owned());
        let variant = shell("ssh.variant").unwrap_or_default().to_lowercase();
        let program = command.split_whitespace().next().unwrap_or_default();
        let name = program
            .trim_matches(['\'', '"'])
            .rsplit('/')
            .next()
            .unwrap_or_default();
        let openssh = match variant.as_str() {
            "" | "auto" => !["plink", "putty", "tortoiseplink"]
                .iter()
                .any(|other| name.to_lowercase().starts_with(other)),
            other => other == "ssh",
        };
        if openssh {
            Ssh(format!("{command} -o BatchMode=yes"))
        } else {
            Ssh(command)
        }
    }
}
