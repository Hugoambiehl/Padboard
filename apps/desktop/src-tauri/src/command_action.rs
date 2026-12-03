//! The command action (#37): a program and its arguments, no shell.
//!
//! A command runs only once the PC's user approved it in the editor
//! (SECURITY.md): what is approved is a fingerprint of the program, its
//! arguments and its folder, kept in `command-approvals.json`
//! (owner-only). A command changed by hand in `profiles.json`, or brought
//! by an imported profile, runs nothing until approved. Its output goes
//! to the log (cut), never to the tablet. Padboard waits for its end up
//! to its time limit, then leaves it running.

use std::collections::BTreeSet;
use std::process::Stdio;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use padboard_actions::{ActionError, COMMAND_DEFAULT_TIMEOUT_MS, CommandAction};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

use crate::storage::{ConfigDir, Document};

/// Output kept for the log, per stream.
const LOGGED_OUTPUT: usize = 2048;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedCommands {
    /// [`fingerprint`]s.
    pub approved: BTreeSet<String>,
    /// « Ouvrir » targets imported from a pack that start a program (#38):
    /// they wait for the same approval ([`open_fingerprint`]s).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub pack_opens: BTreeSet<String>,
}

impl Document for ApprovedCommands {
    const FILE: &'static str = "command-approvals.json";
    const VERSION: u32 = 1;
    const PRIVATE: bool = true;
}

/// What an approval covers: program, arguments, folder (not the timeout).
#[must_use]
pub fn fingerprint(command: &CommandAction) -> String {
    let what = serde_json::json!([command.program, command.args, command.cwd]);
    let digest = Sha256::digest(what.to_string().as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The approved commands.
/// An « Ouvrir » target's fingerprint.
#[must_use]
pub fn open_fingerprint(target: &str) -> String {
    let digest = Sha256::digest(format!("open\0{}", target.trim()).as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Default)]
pub struct Approvals {
    /// `None` in unit tests: kept in memory only.
    config: Option<ConfigDir>,
    approved: Mutex<ApprovedCommands>,
}

impl Approvals {
    #[must_use]
    pub fn load(config: ConfigDir) -> Self {
        let approved = config.load_or_init(ApprovedCommands::default);
        Self {
            config: Some(config),
            approved: Mutex::new(approved),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ApprovedCommands> {
        self.approved.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[must_use]
    pub fn is_approved(&self, command: &CommandAction) -> bool {
        self.lock().approved.contains(&fingerprint(command))
    }

    /// Approves `commands`; how many were not yet.
    /// Whether an « Ouvrir » target from a pack still waits for approval.
    #[must_use]
    pub fn open_waits(&self, target: &str) -> bool {
        self.lock().pack_opens.contains(&open_fingerprint(target))
    }

    /// « Ouvrir » targets just imported from a pack that start a program:
    /// they run only once approved.
    pub fn hold_opens<'a>(&self, targets: impl IntoIterator<Item = &'a str>) {
        let mut approved = self.lock();
        let before = approved.pack_opens.len();
        approved
            .pack_opens
            .extend(targets.into_iter().map(open_fingerprint));
        if approved.pack_opens.len() != before {
            self.save(&approved);
        }
    }

    /// Approves « Ouvrir » targets from a pack; how many were waiting.
    pub fn approve_opens<'a>(&self, targets: impl IntoIterator<Item = &'a str>) -> usize {
        let mut approved = self.lock();
        let mut released = 0;
        for target in targets {
            if approved.pack_opens.remove(&open_fingerprint(target)) {
                tracing::info!(target, "program from a pack approved");
                released += 1;
            }
        }
        if released > 0 {
            self.save(&approved);
        }
        released
    }

    fn save(&self, approved: &ApprovedCommands) {
        if let Some(config) = &self.config
            && let Err(e) = config.save(approved)
        {
            tracing::warn!(error = %e, "cannot save the approvals");
        }
    }

    pub fn approve<'a>(&self, commands: impl IntoIterator<Item = &'a CommandAction>) -> usize {
        let mut approved = self.lock();
        let mut added = 0;
        for command in commands {
            if approved.approved.insert(fingerprint(command)) {
                tracing::info!(program = %command.program, args = command.args.len(), "command approved");
                added += 1;
            }
        }
        if added > 0
            && let Some(config) = &self.config
            && let Err(e) = config.save(&*approved)
        {
            tracing::warn!(error = %e, "cannot save the approved commands");
        }
        added
    }
}

/// Runs `command` (already approved and validated) and waits for its end
/// up to its time limit. Past it, the program is left running (a program
/// started with arguments, Notepad or OBS, must not be closed): the press
/// counts as done, and its end is logged whenever it comes.
///
/// # Errors
/// Not started, or ended within the time limit with a non-zero code.
pub async fn run(command: &CommandAction) -> Result<(), ActionError> {
    let timeout = Duration::from_millis(u64::from(
        command.timeout_ms.unwrap_or(COMMAND_DEFAULT_TIMEOUT_MS),
    ));
    let program = command.program.trim().to_owned();
    let mut process = tokio::process::Command::new(&program);
    process
        .args(&command.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    match command.cwd.as_deref().filter(|d| !d.trim().is_empty()) {
        Some(dir) => {
            process.current_dir(dir);
        }
        None => {
            if let Some(home) = home_dir() {
                process.current_dir(home);
            }
        }
    }
    // Its own process group: it never gets Padboard's terminal signals.
    #[cfg(unix)]
    process.process_group(0);
    #[cfg(windows)]
    {
        // No console window for console programs.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        process.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = process.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            ActionError::Unavailable(format!("{program} was not found"))
        }
        _ => ActionError::Failed(format!("cannot start {program}: {e}")),
    })?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    // Waited for in its own task, which outlives the press if needed.
    let (done, finished) = tokio::sync::oneshot::channel();
    let name = program.clone();
    tokio::spawn(async move {
        let (status, out, err) = tokio::join!(child.wait(), read_all(stdout), read_all(stderr));
        let code = status
            .as_ref()
            .ok()
            .and_then(std::process::ExitStatus::code);
        tracing::info!(
            program = %name,
            code,
            stdout = %cut(&out),
            stderr = %cut(&err),
            "command finished",
        );
        let _ = done.send(status);
    });
    let status = match tokio::time::timeout(timeout, finished).await {
        Err(_) => {
            tracing::info!(%program, ?timeout, "command still running: left running");
            return Ok(());
        }
        Ok(Err(_)) => return Err(ActionError::Failed(format!("{program}: lost"))),
        Ok(Ok(status)) => status.map_err(|e| ActionError::Failed(format!("{program}: {e}")))?,
    };
    if status.success() {
        Ok(())
    } else {
        Err(ActionError::Failed(match status.code() {
            Some(code) => format!("{program} exited with code {code}"),
            None => format!("{program} was stopped by a signal"),
        }))
    }
}

async fn read_all(pipe: Option<impl tokio::io::AsyncRead + Unpin>) -> Vec<u8> {
    let mut buffer = Vec::new();
    if let Some(mut pipe) = pipe {
        // Only what the log shows is kept; the rest is read and dropped,
        // so the program never blocks on a full pipe.
        let mut chunk = [0u8; 4096];
        while let Ok(n) = pipe.read(&mut chunk).await {
            if n == 0 {
                break;
            }
            if buffer.len() < LOGGED_OUTPUT + 1 {
                buffer.extend_from_slice(&chunk[..n]);
            }
        }
    }
    buffer
}

fn cut(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(LOGGED_OUTPUT)]);
    let text = text.trim_end();
    if bytes.len() > LOGGED_OUTPUT {
        format!("{text}… (cut)")
    } else {
        text.to_owned()
    }
}

fn home_dir() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    let var = "USERPROFILE";
    #[cfg(not(windows))]
    let var = "HOME";
    std::env::var_os(var).map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(program: &str, args: &[&str]) -> CommandAction {
        CommandAction {
            program: program.into(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            cwd: None,
            timeout_ms: None,
        }
    }

    #[test]
    fn programs_from_a_pack_wait_for_approval_and_it_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let approvals = Approvals::load(ConfigDir::open(dir.path()).unwrap());
        assert!(!approvals.open_waits("C:\\Games\\ets2.exe"));
        approvals.hold_opens(["C:\\Games\\ets2.exe", "run.bat"]);
        assert!(approvals.open_waits(" C:\\Games\\ets2.exe "), "trimmed");
        // Read again from the file.
        let again = Approvals::load(ConfigDir::open(dir.path()).unwrap());
        assert!(again.open_waits("run.bat"));
        assert_eq!(again.approve_opens(["run.bat", "other.exe"]), 1);
        assert!(!again.open_waits("run.bat"));
        assert!(again.open_waits("C:\\Games\\ets2.exe"));
        let again = Approvals::load(ConfigDir::open(dir.path()).unwrap());
        assert!(!again.open_waits("run.bat"));
    }

    #[test]
    fn approvals_cover_program_arguments_and_folder() {
        let dir = tempfile::tempdir().unwrap();
        let approvals = Approvals::load(ConfigDir::open(dir.path()).unwrap());
        let echo = command("echo", &["a b"]);
        assert!(!approvals.is_approved(&echo));
        assert_eq!(approvals.approve([&echo]), 1);
        assert_eq!(approvals.approve([&echo]), 0);
        assert!(approvals.is_approved(&echo));
        // The timeout is not what is approved; the rest is.
        let longer = CommandAction {
            timeout_ms: Some(1000),
            ..echo.clone()
        };
        assert!(approvals.is_approved(&longer));
        assert!(!approvals.is_approved(&command("echo", &["a", "b"])));
        assert!(!approvals.is_approved(&command("rm", &["a b"])));
        let elsewhere = CommandAction {
            cwd: Some("/tmp".into()),
            ..echo.clone()
        };
        assert!(!approvals.is_approved(&elsewhere));
        // Kept on disk.
        let again = Approvals::load(ConfigDir::open(dir.path()).unwrap());
        assert!(again.is_approved(&echo));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn commands_run_without_a_shell_and_report_failures() {
        // No shell: `$HOME` and `;` reach the program as they are.
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let script = format!("printf '%s' \"$1\" > '{}'", out.display());
        run(&command("sh", &["-c", &script, "sh", "$HOME; rm -rf x"]))
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "$HOME; rm -rf x");

        let err = run(&command("false", &[])).await.unwrap_err();
        assert!(err.to_string().contains("exited with code 1"), "{err}");
        let err = run(&command("padboard-no-such-program", &[]))
            .await
            .unwrap_err();
        assert!(matches!(err, ActionError::Unavailable(_)), "{err}");
        // Past its time limit: left running, the press done.
        let mark = dir.path().join("late");
        let script = format!("sleep 0.5; touch '{}'", mark.display());
        let slow = CommandAction {
            timeout_ms: Some(100),
            ..command("sh", &["-c", &script])
        };
        let started = std::time::Instant::now();
        run(&slow).await.unwrap();
        assert!(started.elapsed() < Duration::from_millis(400));
        assert!(!mark.exists());
        tokio::time::sleep(Duration::from_millis(800)).await;
        assert!(mark.exists(), "the program went on");
    }
}
