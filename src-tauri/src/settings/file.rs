//! The settings file: how it is read, what happens when it is damaged, and how
//! it is replaced.
//!
//! Two rules keep the user's data safe. Content that can be read but makes no
//! sense is moved aside under a new name before anything is written. A file
//! that cannot be read at all is left alone, and nothing is written.

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::Serialize;
use serde_json::Value;

use super::SettingsCommandError;

pub(super) const FILE_NAME: &str = "settings.json";
const MAX_BYTES: u64 = 16 * 1024 * 1024;

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) type Document = BTreeMap<String, Value>;

/// What had to be done to end up with usable settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Recovery {
    /// The names the damaged files have now. They stay in the settings folder.
    kept_as: Vec<String>,
    restored_from: RestoredFrom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum RestoredFrom {
    Backup,
    Defaults,
}

/// What a file holds. A failure to read it is not among these: it says nothing
/// about the content, so nothing may be decided from it.
#[derive(Debug, PartialEq)]
enum Content {
    Missing,
    /// Read, but not a settings document: empty, too large or not valid JSON.
    Damaged,
    Valid(Document),
}

/// Reads the settings. In place of a missing or damaged file, it returns the
/// best that is left: what the running app knows, then the backup, then an
/// empty document.
pub(super) fn read(
    path: &Path,
    known: Option<&Document>,
) -> Result<(Document, Option<Recovery>), SettingsCommandError> {
    let primary = match read_content(path)? {
        Content::Valid(document) => return Ok((document, None)),
        content => content,
    };
    if let Some(document) = known {
        // Nothing is lost, so there is nothing to tell the user. A damaged file
        // stays until the next save replaces it. If the app crashes first, the
        // next start still finds the damage and reports it.
        return Ok((document.clone(), None));
    }

    let backup_path = backup_path(path);
    // Read before anything is moved, so that a failure here changes nothing.
    let backup = read_content(&backup_path)?;

    let mut kept_as = Vec::new();
    if primary == Content::Damaged {
        kept_as.push(move_aside(path)?);
    }
    if backup == Content::Damaged {
        kept_as.push(move_aside(&backup_path)?);
    }

    let (document, restored_from) = match backup {
        Content::Valid(document) => (document, RestoredFrom::Backup),
        Content::Missing | Content::Damaged => (Document::new(), RestoredFrom::Defaults),
    };
    if restored_from == RestoredFrom::Backup || !kept_as.is_empty() {
        log::warn!(
            target: "prompter::settings",
            "event=settings_recovered restored_from={restored_from:?} damaged_files={}",
            kept_as.len()
        );
    }
    let recovery = (!kept_as.is_empty()).then_some(Recovery {
        kept_as,
        restored_from,
    });
    Ok((document, recovery))
}

fn read_content(path: &Path) -> Result<Content, SettingsCommandError> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Content::Missing),
        Err(error) => return Err(io_failure("settings_open_failed", error)),
    };

    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| io_failure("settings_read_failed", error))?;
    if bytes.len() as u64 > MAX_BYTES {
        log::warn!(
            target: "prompter::settings",
            "event=settings_decode_failed reason=too_large"
        );
        return Ok(Content::Damaged);
    }

    match serde_json::from_slice(&bytes) {
        Ok(document) => Ok(Content::Valid(document)),
        Err(error) => {
            // The position and the kind of mistake, but never the content.
            log::warn!(
                target: "prompter::settings",
                "event=settings_decode_failed reason={:?} line={} column={}",
                error.classify(),
                error.line(),
                error.column()
            );
            Ok(Content::Damaged)
        }
    }
}

/// Gives a damaged file a name nothing else uses. Returns that name.
fn move_aside(path: &Path) -> Result<String, SettingsCommandError> {
    let mut number = 1;
    loop {
        let name = format!("settings.damaged-{number}.json");
        let target = path.with_file_name(&name);
        let is_taken = target
            .try_exists()
            .map_err(|error| io_failure("settings_keep_damaged_failed", error))?;
        if !is_taken {
            fs::rename(path, &target)
                .map_err(|error| io_failure("settings_keep_damaged_failed", error))?;
            return Ok(name);
        }
        number += 1;
    }
}

/// Replaces the settings in one step, after copying the current ones to the
/// backup, or moving them aside if they are damaged. A crash or a power cut
/// leaves either the old or the new document.
pub(super) fn write(path: &Path, document: &Document) -> Result<(), SettingsCommandError> {
    let bytes = serde_json::to_vec(document).map_err(|error| {
        log::warn!(
            target: "prompter::settings",
            "event=settings_encode_failed reason={error}"
        );
        SettingsCommandError::unavailable("Prompter could not prepare the settings update.")
    })?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(SettingsCommandError::invalid_request(
            "The settings update is too large to save safely.",
        ));
    }

    let directory = path.parent().ok_or_else(|| {
        SettingsCommandError::unavailable("Prompter could not locate its settings folder.")
    })?;
    fs::create_dir_all(directory)
        .map_err(|error| io_failure("settings_directory_create_failed", error))?;

    let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary_path = directory.join(format!(
        ".{FILE_NAME}.{}.{sequence}.tmp",
        std::process::id()
    ));
    let backup_temporary_path = directory.join(format!(
        ".{FILE_NAME}.bak.{}.{sequence}.tmp",
        std::process::id()
    ));

    let write_result = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }

        let mut file = options
            .open(&temporary_path)
            .map_err(|error| io_failure("settings_temp_open_failed", error))?;
        file.write_all(&bytes)
            .map_err(|error| io_failure("settings_write_failed", error))?;
        file.sync_all()
            .map_err(|error| io_failure("settings_file_sync_failed", error))?;
        drop(file);

        match read_content(path)? {
            Content::Missing => {}
            Content::Valid(_) => {
                fs::copy(path, &backup_temporary_path)
                    .map_err(|error| io_failure("settings_backup_copy_failed", error))?;
                File::open(&backup_temporary_path)
                    .and_then(|backup_file| backup_file.sync_all())
                    .map_err(|error| io_failure("settings_backup_sync_failed", error))?;
                fs::rename(&backup_temporary_path, backup_path(path))
                    .map_err(|error| io_failure("settings_backup_replace_failed", error))?;
            }
            // Damaged while the app ran. It must not replace the good backup.
            Content::Damaged => {
                move_aside(path)?;
                log::warn!(
                    target: "prompter::settings",
                    "event=settings_recovered restored_from=Memory damaged_files=1"
                );
            }
        }

        fs::rename(&temporary_path, path)
            .map_err(|error| io_failure("settings_replace_failed", error))?;
        File::open(directory)
            .and_then(|directory_file| directory_file.sync_all())
            .map_err(|error| io_failure("settings_directory_sync_failed", error))?;
        Ok(())
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&temporary_path);
        let _ = fs::remove_file(&backup_temporary_path);
    }
    write_result
}

fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
}

fn io_failure(event: &'static str, error: io::Error) -> SettingsCommandError {
    log::warn!(target: "prompter::settings", "event={event} reason={error}");
    SettingsCommandError::unavailable("Prompter could not access its settings file.")
}

#[cfg(test)]
mod tests {
    use super::{super::test_folder::TestFolder, *};
    use crate::contract::{self, every_variant};

    const GOOD: &str = r#"{"theme":"dark"}"#;
    const OLDER: &str = r#"{"theme":"light"}"#;

    fn document(json: &str) -> Document {
        serde_json::from_str(json).expect("the test document should be valid")
    }

    #[test]
    fn a_repair_reaches_the_frontend_as_agreed() {
        let recovery = Recovery {
            kept_as: vec!["settings.damaged-1.json".into()],
            restored_from: RestoredFrom::Backup,
        };

        assert_eq!(
            serde_json::json!(recovery),
            contract::entry("replies", "settings")["recovery"]
        );
        assert_eq!(
            serde_json::json!(every_variant!(RestoredFrom { Backup, Defaults })),
            contract::entry("values", "settingsRestoredFrom")
        );
    }

    #[test]
    fn a_document_survives_a_round_trip_with_keys_nobody_knows() {
        let folder = TestFolder::new();
        let written = document(r#"{"theme":"dark","futureKey":{"nested":[1,null,"é"]}}"#);

        write(&folder.settings(), &written).unwrap();

        assert_eq!(read(&folder.settings(), None).unwrap(), (written, None));
    }

    /// Copied from a file the release before this change had written, with
    /// invented instructions. It must keep loading as it is.
    #[test]
    fn a_file_from_the_previous_release_is_read_unchanged() {
        const PREVIOUS_RELEASE: &str = r#"{"newChatMode":"button","newChatOverrides":{"gemini":{"url":"https://gemini.google.com/app"}},"presets":{"instructions":[{"afterText":"","beforeText":"Fix the grammar.\nKeep my tone.","color":"violet","id":"polish","name":"Polish ✨"},{"afterText":"Answer in German.","beforeText":"Übersetze:","color":"blue","id":"6f1c0c5e-1c1e-4c55-9d0e-3f1b7f0f7a10","name":"日本語"}],"version":2},"provider":"gemini","quickCaptureShortcut":"alt+super+KeyJ","selectedInstructionId":"polish","theme":"dark","windowFrame":"1180x760@120,80"}"#;
        let folder = TestFolder::new();
        fs::write(folder.settings(), PREVIOUS_RELEASE).unwrap();

        let (loaded, recovery) = read(&folder.settings(), None).unwrap();

        assert_eq!(recovery, None);
        assert_eq!(serde_json::to_string(&loaded).unwrap(), PREVIOUS_RELEASE);
        write(&folder.settings(), &loaded).unwrap();
        assert_eq!(
            folder.files(),
            [
                ("settings.json".into(), PREVIOUS_RELEASE.into()),
                ("settings.json.bak".into(), PREVIOUS_RELEASE.into())
            ]
        );
    }

    #[test]
    fn a_damaged_file_is_kept_and_the_best_remaining_source_is_used() {
        struct Case {
            name: &'static str,
            primary: Option<&'static str>,
            backup: Option<&'static str>,
            document: &'static str,
            kept: &'static [(&'static str, &'static str)],
            restored_from: Option<RestoredFrom>,
        }
        let cases = [
            Case {
                name: "nothing stored yet",
                primary: None,
                backup: None,
                document: "{}",
                kept: &[],
                restored_from: None,
            },
            Case {
                name: "a missing file is replaced by its backup",
                primary: None,
                backup: Some(OLDER),
                document: OLDER,
                kept: &[],
                restored_from: None,
            },
            Case {
                name: "a damaged backup does not matter while the file is good",
                primary: Some(GOOD),
                backup: Some("{"),
                document: GOOD,
                kept: &[],
                restored_from: None,
            },
            Case {
                name: "a truncated file",
                primary: Some(r#"{"theme":"da"#),
                backup: Some(OLDER),
                document: OLDER,
                kept: &[("settings.damaged-1.json", r#"{"theme":"da"#)],
                restored_from: Some(RestoredFrom::Backup),
            },
            Case {
                name: "an empty file",
                primary: Some(""),
                backup: Some(OLDER),
                document: OLDER,
                kept: &[("settings.damaged-1.json", "")],
                restored_from: Some(RestoredFrom::Backup),
            },
            Case {
                name: "valid JSON that is not a settings document",
                primary: Some("[1,2]"),
                backup: None,
                document: "{}",
                kept: &[("settings.damaged-1.json", "[1,2]")],
                restored_from: Some(RestoredFrom::Defaults),
            },
            Case {
                name: "only a damaged backup",
                primary: None,
                backup: Some("oops"),
                document: "{}",
                kept: &[("settings.damaged-1.json", "oops")],
                restored_from: Some(RestoredFrom::Defaults),
            },
            Case {
                name: "both damaged",
                primary: Some("first"),
                backup: Some("second"),
                document: "{}",
                kept: &[
                    ("settings.damaged-1.json", "first"),
                    ("settings.damaged-2.json", "second"),
                ],
                restored_from: Some(RestoredFrom::Defaults),
            },
        ];

        for case in cases {
            let folder = TestFolder::new();
            let path = folder.settings();
            if let Some(content) = case.primary {
                fs::write(&path, content).unwrap();
            }
            if let Some(content) = case.backup {
                fs::write(backup_path(&path), content).unwrap();
            }

            let (loaded, recovery) = read(&path, None).unwrap();

            assert_eq!(loaded, document(case.document), "{}", case.name);
            let kept_as: Vec<String> = case.kept.iter().map(|(name, _)| (*name).into()).collect();
            assert_eq!(
                recovery,
                case.restored_from.map(|restored_from| Recovery {
                    kept_as,
                    restored_from
                }),
                "{}",
                case.name
            );
            let files = folder.files();
            for (name, content) in case.kept {
                let kept = ((*name).to_owned(), (*content).to_owned());
                assert!(files.contains(&kept), "{}: {files:?}", case.name);
            }

            // The next save, and the start after it, find nothing left to repair.
            write(&path, &document(GOOD)).unwrap();
            assert_eq!(read(&path, None).unwrap(), (document(GOOD), None));
        }
    }

    #[test]
    fn a_damaged_file_never_takes_the_place_of_an_earlier_one() {
        let folder = TestFolder::new();
        for content in ["first", "second", "third"] {
            fs::write(folder.settings(), content).unwrap();
            read(&folder.settings(), None).unwrap();
        }

        assert_eq!(
            folder.files(),
            [
                ("settings.damaged-1.json".into(), "first".into()),
                ("settings.damaged-2.json".into(), "second".into()),
                ("settings.damaged-3.json".into(), "third".into())
            ]
        );
    }

    #[test]
    fn an_oversized_file_is_kept_aside() {
        let folder = TestFolder::new();
        let oversized = vec![b' '; MAX_BYTES as usize + 1];
        fs::write(folder.settings(), &oversized).unwrap();

        let (loaded, recovery) = read(&folder.settings(), None).unwrap();

        assert!(loaded.is_empty());
        assert_eq!(recovery.unwrap().kept_as, ["settings.damaged-1.json"]);
        assert_eq!(folder.files()[0].1.len(), oversized.len());
    }

    /// Opening a folder works, reading it does not. That stands in for a disk
    /// error, which says nothing about what the file contains.
    #[test]
    fn a_file_that_cannot_be_read_stops_everything_and_changes_nothing() {
        let unreadable_primary = TestFolder::new();
        fs::create_dir(unreadable_primary.settings()).unwrap();
        fs::write(backup_path(&unreadable_primary.settings()), OLDER).unwrap();

        assert!(read(&unreadable_primary.settings(), None).is_err());
        assert!(unreadable_primary.settings().is_dir());
        assert_eq!(
            unreadable_primary.files(),
            [("settings.json.bak".into(), OLDER.into())]
        );

        let unreadable_backup = TestFolder::new();
        fs::write(unreadable_backup.settings(), "damaged").unwrap();
        fs::create_dir(backup_path(&unreadable_backup.settings())).unwrap();

        assert!(read(&unreadable_backup.settings(), None).is_err());
        assert_eq!(
            unreadable_backup.files(),
            [("settings.json".into(), "damaged".into())]
        );
    }

    #[test]
    fn a_save_after_a_recovery_keeps_the_good_backup() {
        let folder = TestFolder::new();
        let path = folder.settings();
        write(&path, &document(OLDER)).unwrap();
        write(&path, &document(GOOD)).unwrap();
        fs::write(&path, "not json").unwrap();

        let (mut recovered, _) = read(&path, None).unwrap();
        assert_eq!(recovered, document(OLDER));
        recovered.insert("provider".into(), "gemini".into());
        write(&path, &recovered).unwrap();

        assert_eq!(read(&path, None).unwrap(), (recovered, None));
        assert_eq!(
            read_content(&backup_path(&path)).unwrap(),
            Content::Valid(document(OLDER))
        );
    }

    #[test]
    fn a_damaged_file_never_becomes_the_backup_and_is_kept() {
        let folder = TestFolder::new();
        let path = folder.settings();
        fs::write(backup_path(&path), OLDER).unwrap();
        fs::write(&path, "damaged after it was read").unwrap();

        write(&path, &document(GOOD)).unwrap();

        assert_eq!(
            folder.files(),
            [
                (
                    "settings.damaged-1.json".into(),
                    "damaged after it was read".into()
                ),
                ("settings.json".into(), GOOD.into()),
                ("settings.json.bak".into(), OLDER.into())
            ]
        );
    }

    #[test]
    fn a_failed_save_leaves_the_file_as_it_was_and_nothing_behind() {
        let folder = TestFolder::new();
        let path = folder.settings();
        write(&path, &document(GOOD)).unwrap();
        // A folder in its place makes the backup impossible to replace.
        fs::create_dir(backup_path(&path)).unwrap();

        assert!(write(&path, &document(OLDER)).is_err());

        assert_eq!(folder.files(), [("settings.json".into(), GOOD.into())]);
    }

    #[test]
    fn an_oversized_document_is_refused_before_anything_is_written() {
        let folder = TestFolder::new();
        let mut oversized = Document::new();
        oversized.insert("presets".into(), "x".repeat(MAX_BYTES as usize).into());

        assert!(write(&folder.settings(), &oversized).is_err());
        assert!(folder.files().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_the_settings_and_their_backup() {
        use std::os::unix::fs::PermissionsExt;

        let folder = TestFolder::new();
        let path = folder.settings();
        write(&path, &document(OLDER)).unwrap();
        write(&path, &document(GOOD)).unwrap();

        for file in [backup_path(&path), path] {
            let mode = fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{}", file.display());
        }
    }
}
