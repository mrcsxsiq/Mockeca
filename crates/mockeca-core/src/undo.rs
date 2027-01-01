//! Nothing that Mockeca changes on the machine outlives it.
//!
//! The commands that undo a change are written to a file before the change is made. The process
//! that made it holds a lock on the file and runs them when it stops. A helper process does it
//! if that process dies, and if both die, the next run does.

use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, BufRead, Read, Seek, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};

/// What the helper reads when there is nothing for it to do.
const DONE: &str = "done";

/// A command that takes a change back. Running it again changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoCommand {
    pub program: String,
    pub args: Vec<String>,
}

impl UndoCommand {
    fn run(&self) -> Result<(), String> {
        let failed = |reason: String| format!("{} {}: {reason}", self.program, self.args.join(" "));
        let output = Command::new(&self.program)
            .args(&self.args)
            .output()
            .map_err(|error| failed(error.to_string()))?;
        if output.status.success() {
            return Ok(());
        }
        let text = [output.stderr, output.stdout].concat();
        Err(failed(String::from_utf8_lossy(&text).trim().to_owned()))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum UndoError {
    #[error("another mockeca is running and has changed settings of this Mac")]
    InUse,
    #[error("could not keep the commands that undo the changes: {0}")]
    File(#[from] io::Error),
}

/// The changes of this process, and the helper that watches it.
pub struct Changes {
    path: PathBuf,
    /// Locked for as long as this process lives.
    file: File,
    commands: Vec<UndoCommand>,
    helper: Child,
}

impl Changes {
    /// Runs what an earlier run left behind, then starts the helper. `helper` must call
    /// [`watch`] with `path`.
    pub fn start(path: &Path, mut helper: Command) -> Result<(Self, Vec<String>), UndoError> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = open(path)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(UndoError::InUse),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
        let failures = run_all(&read(&mut file)?);
        write(&mut file, &[])?;

        let helper = helper
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Out of the group of the terminal, so that Ctrl-C there does not reach it.
            .process_group(0)
            .spawn()?;

        let changes = Self {
            path: path.to_owned(),
            file,
            commands: Vec::new(),
            helper,
        };
        Ok((changes, failures))
    }

    /// Keeps the commands that undo a change. Call it before making the change.
    pub fn will_change(
        &mut self,
        undo: impl IntoIterator<Item = UndoCommand>,
    ) -> Result<(), UndoError> {
        self.commands.extend(undo);
        write(&mut self.file, &self.commands)?;
        Ok(())
    }

    /// Takes every change back and returns the commands that failed.
    pub fn undo(mut self) -> Vec<String> {
        self.take_back()
    }

    fn take_back(&mut self) -> Vec<String> {
        let failures = run_all(&std::mem::take(&mut self.commands));
        if failures.is_empty() {
            // Nothing left for the helper or for the next run.
            let _ = fs::remove_file(&self.path);
            if let Some(mut stdin) = self.helper.stdin.take() {
                let _ = writeln!(stdin, "{DONE}");
            }
        }
        // Closing the pipe lets the helper try again what failed here.
        self.helper.stdin.take();
        let _ = self.file.unlock();
        let _ = self.helper.wait();
        failures
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        if !self.commands.is_empty() {
            self.take_back();
        }
    }
}

/// The helper: waits for the process that made the changes to end, and takes them back unless
/// it says that it did. `input` is the pipe from that process.
pub fn watch(path: &Path, input: impl BufRead) {
    if input.lines().next().and_then(Result::ok).as_deref() == Some(DONE) {
        return;
    }
    let Ok(mut file) = OpenOptions::new().read(true).write(true).open(path) else {
        return;
    };
    // The lock of the dead process may take a moment to go.
    for _ in 0..50 {
        match file.try_lock() {
            Ok(()) => {
                if let Ok(commands) = read(&mut file)
                    && run_all(&commands).is_empty()
                {
                    let _ = fs::remove_file(path);
                }
                return;
            }
            Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(100)),
            Err(TryLockError::Error(_)) => return,
        }
    }
    // Still locked: another run has started, and it took care of these changes.
}

fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

fn read(file: &mut File) -> io::Result<Vec<UndoCommand>> {
    let mut text = String::new();
    file.rewind()?;
    file.read_to_string(&mut text)?;
    // A file cut short by a crash while it was written holds nothing that was changed yet.
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

fn write(file: &mut File, commands: &[UndoCommand]) -> io::Result<()> {
    let text = serde_json::to_string(commands)?;
    file.set_len(0)?;
    file.rewind()?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// Runs them all, even after a failure, and returns the failures.
fn run_all(commands: &[UndoCommand]) -> Vec<String> {
    commands.iter().filter_map(|c| c.run().err()).collect()
}
