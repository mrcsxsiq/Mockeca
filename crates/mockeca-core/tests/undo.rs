//! What Mockeca changes is taken back when it stops, when it is killed and on the next run.

use std::{
    io::{BufRead, Cursor},
    path::{Path, PathBuf},
    process::Command,
};

use mockeca_core::undo::{self, Changes, UndoCommand, UndoError};

/// A folder of its own for each test, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mockeca-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn join(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The change being undone is the creation of `marker`: undoing it removes the file.
fn remove(marker: &Path) -> UndoCommand {
    UndoCommand {
        program: "/bin/rm".to_owned(),
        args: vec!["-f".to_owned(), marker.display().to_string()],
    }
}

/// Stands for the helper process: it only has to read its input until the end.
fn idle_helper() -> Command {
    Command::new("/bin/cat")
}

#[test]
fn stopping_takes_the_changes_back() {
    let folder = Folder::new("stop");
    let (file, marker) = (folder.join("undo.json"), folder.join("marker"));
    let (mut changes, _) = Changes::start(&file, idle_helper()).unwrap();
    changes.will_change([remove(&marker)]).unwrap();
    std::fs::write(&marker, "").unwrap();

    assert_eq!(changes.undo(), Vec::<String>::new());

    assert!(!marker.exists());
    assert!(!file.exists());
}

#[test]
fn dropping_takes_the_changes_back() {
    let folder = Folder::new("drop");
    let (file, marker) = (folder.join("undo.json"), folder.join("marker"));
    let (mut changes, _) = Changes::start(&file, idle_helper()).unwrap();
    changes.will_change([remove(&marker)]).unwrap();
    std::fs::write(&marker, "").unwrap();

    drop(changes);

    assert!(!marker.exists());
}

#[test]
fn a_failed_command_is_reported_and_kept_for_the_next_run() {
    let folder = Folder::new("failure");
    let file = folder.join("undo.json");
    let failing = UndoCommand {
        program: "/usr/bin/false".to_owned(),
        args: vec![],
    };
    let (mut changes, _) = Changes::start(&file, idle_helper()).unwrap();
    changes.will_change([failing]).unwrap();

    assert_eq!(changes.undo().len(), 1);

    let (_changes, failures) = Changes::start(&file, idle_helper()).unwrap();
    assert_eq!(failures.len(), 1);
}

#[test]
fn only_one_process_changes_settings_at_a_time() {
    let folder = Folder::new("lock");
    let file = folder.join("undo.json");
    let (_changes, _) = Changes::start(&file, idle_helper()).unwrap();

    assert!(matches!(
        Changes::start(&file, idle_helper()),
        Err(UndoError::InUse)
    ));
}

#[test]
fn the_next_run_takes_back_what_was_left() {
    let folder = Folder::new("leftovers");
    let (file, marker) = (folder.join("undo.json"), folder.join("marker"));
    std::fs::write(&marker, "").unwrap();
    // What a run that was killed, with its helper, leaves behind.
    std::fs::write(&file, serde_json::to_string(&[remove(&marker)]).unwrap()).unwrap();

    let (_changes, failures) = Changes::start(&file, idle_helper()).unwrap();

    assert!(failures.is_empty());
    assert!(!marker.exists());
}

#[test]
fn the_helper_takes_the_changes_back_when_the_process_dies() {
    let folder = Folder::new("helper");
    let (file, marker) = (folder.join("undo.json"), folder.join("marker"));
    std::fs::write(&marker, "").unwrap();
    std::fs::write(&file, serde_json::to_string(&[remove(&marker)]).unwrap()).unwrap();

    // The pipe ends without a word, as when the process is killed.
    undo::watch(&file, Cursor::new(""));

    assert!(!marker.exists());
    assert!(!file.exists());
}

#[test]
fn the_helper_does_nothing_when_told_it_is_done() {
    let folder = Folder::new("done");
    let (file, marker) = (folder.join("undo.json"), folder.join("marker"));
    std::fs::write(&marker, "").unwrap();
    std::fs::write(&file, serde_json::to_string(&[remove(&marker)]).unwrap()).unwrap();

    let input: Box<dyn BufRead> = Box::new(Cursor::new("done\n"));
    undo::watch(&file, input);

    assert!(marker.exists());
}
