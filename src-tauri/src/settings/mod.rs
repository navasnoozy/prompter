//! User settings: which keys exist, who may change them, and in which order
//! changes apply. `file` looks after the document on disk.

mod file;
#[cfg(test)]
mod test_folder;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::{Mutex, MutexGuard};

use file::{Document, Recovery};

const LOAD_CONTRACT_VERSION: u8 = 2;
const ERROR_CONTRACT_VERSION: u8 = 1;

const ALLOWED_KEYS: [&str; 8] = [
    "presets",
    "unreadablePresets",
    "selectedInstructionId",
    THEME_KEY,
    PROVIDER_KEY,
    "newChatMode",
    "newChatOverrides",
    "unreadableNewChatOverrides",
];

/// The appearance chosen in Settings. The frontend writes it, and the Rust side
/// reads it once, to apply it before the window is shown.
pub(crate) const THEME_KEY: &str = "theme";

/// The provider that was used last. The frontend writes it, and the Rust side
/// reads it once, to load that page before the frontend is ready.
pub(crate) const PROVIDER_KEY: &str = "provider";

/// The Quick Capture accelerator, owned by the Rust side.
pub(crate) const QUICK_CAPTURE_SHORTCUT_KEY: &str = "quickCaptureShortcut";

/// The main window's frame, as `WIDTHxHEIGHT@X,Y` in *logical* points.
///
/// Position and size are one value because neither can be judged without the
/// other: whether a position is still on screen depends entirely on how big the
/// window is. `app_lifecycle::window_geometry` explains why the unit is points.
pub(crate) const WINDOW_FRAME_KEY: &str = "windowFrame";

/// The size-only key written by the build that split the window's geometry
/// between this document and `tauri-plugin-window-state`. Read once, to carry a
/// user's size across the upgrade, and never written again.
pub(crate) const LEGACY_WINDOW_SIZE_KEY: &str = "windowSize";

/// Backend-owned keys share the settings document so one atomic write keeps
/// every preference consistent, but they are deliberately absent from
/// `ALLOWED_KEYS`. The webview therefore cannot overwrite them through
/// `save_settings`, and never receives them from `load_settings`; the shortcut
/// reaches the frontend through the validated Quick Capture status instead.
const BACKEND_KEYS: [&str; 3] = [
    QUICK_CAPTURE_SHORTCUT_KEY,
    WINDOW_FRAME_KEY,
    LEGACY_WINDOW_SIZE_KEY,
];

fn is_allowed_key(key: &str) -> bool {
    ALLOWED_KEYS.contains(&key)
}

/// Whoever reads or writes the settings file holds this lock.
#[derive(Default)]
pub(crate) struct SettingsCoordinator {
    /// Tokio's mutex because it serves whoever asked first. `finish_saves`
    /// relies on that. A thread that crashes does not block it either.
    state: Mutex<SettingsState>,
}

impl SettingsCoordinator {
    /// Blocks the calling thread, so never call this from an async function.
    fn lock(&self) -> MutexGuard<'_, SettingsState> {
        self.state.blocking_lock()
    }

    fn finish_saves(&self) {
        drop(self.lock());
    }
}

#[derive(Default)]
struct SettingsState {
    active_session_id: u64,
    latest_revisions: BTreeMap<String, u64>,
    /// What the file held when this process last read or wrote it. It is newer
    /// than the backup if the file is damaged or removed while the app runs.
    document: Option<Document>,
    /// What had to be repaired, until the frontend has been told.
    recovery: Option<Recovery>,
}

impl SettingsState {
    fn read(&mut self, path: &Path) -> Result<&Document, SettingsCommandError> {
        let (document, recovery) = file::read(path, self.document.as_ref())?;
        if recovery.is_some() {
            self.recovery = recovery;
        }
        Ok(self.document.insert(document))
    }

    fn write(&mut self, path: &Path, document: Document) -> Result<(), SettingsCommandError> {
        file::write(path, &document)?;
        self.document = Some(document);
        Ok(())
    }

    /// Starts a new page session and returns what the page may see.
    fn load(&mut self, path: &Path) -> Result<SettingsLoadResponse, SettingsCommandError> {
        // First of all, because a queued command of the previous page must not
        // remain authorized when this load fails and the new page cannot
        // finish booting.
        self.active_session_id += 1;
        self.latest_revisions.clear();

        let mut entries = self.read(path)?.clone();
        entries.retain(|key, _| is_allowed_key(key));
        Ok(SettingsLoadResponse {
            version: LOAD_CONTRACT_VERSION,
            session_id: self.active_session_id,
            entries,
            recovery: self.recovery.take(),
        })
    }

    /// Stores what the page changed. Commands can finish in another order than
    /// they were sent, so a key only ever takes a newer revision.
    fn save(
        &mut self,
        path: &Path,
        mut entries: Document,
        session_id: u64,
        revision: u64,
    ) -> Result<(), SettingsCommandError> {
        if session_id == 0
            || revision == 0
            || entries.is_empty()
            || entries.keys().any(|key| !is_allowed_key(key))
        {
            return Err(SettingsCommandError::invalid_request(
                "The settings update contains an invalid session, revision, or key set.",
            ));
        }
        if session_id != self.active_session_id {
            return Err(SettingsCommandError::invalid_request(
                "The settings update belongs to an inactive session.",
            ));
        }

        entries.retain(|key, _| {
            self.latest_revisions
                .get(key)
                .is_none_or(|latest| revision > *latest)
        });
        if entries.is_empty() {
            return Ok(());
        }

        let saved_keys: Vec<String> = entries.keys().cloned().collect();
        let mut document = self.read(path)?.clone();
        document.append(&mut entries);
        self.write(path, document)?;
        self.latest_revisions
            .extend(saved_keys.into_iter().map(|key| (key, revision)));
        Ok(())
    }

    /// Stores a setting the page never sees, and leaves the others as they are.
    fn save_backend_string(
        &mut self,
        path: &Path,
        key: &str,
        value: &str,
    ) -> Result<(), SettingsCommandError> {
        debug_assert!(BACKEND_KEYS.contains(&key), "{key} is not a backend key");
        let mut document = self.read(path)?.clone();
        document.insert(key.to_owned(), Value::String(value.to_owned()));
        self.write(path, document)
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SettingsLoadResponse {
    version: u8,
    session_id: u64,
    entries: Document,
    /// Present in the first response after damaged settings were repaired.
    recovery: Option<Recovery>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum SettingsErrorCode {
    InvalidRequest,
    Unavailable,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SettingsCommandError {
    version: u8,
    code: SettingsErrorCode,
    message: String,
}

impl SettingsCommandError {
    fn new(code: SettingsErrorCode, message: impl Into<String>) -> Self {
        Self {
            version: ERROR_CONTRACT_VERSION,
            code,
            message: message.into(),
        }
    }

    fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(SettingsErrorCode::InvalidRequest, message)
    }

    fn unavailable(message: impl Into<String>) -> Self {
        Self::new(SettingsErrorCode::Unavailable, message)
    }
}

#[tauri::command]
pub(crate) async fn load_settings(
    app: AppHandle,
) -> Result<SettingsLoadResponse, SettingsCommandError> {
    let response = on_worker_thread(app, SettingsState::load).await?;
    // `scripts/check-app.sh` waits for this event.
    log::info!(
        target: "prompter::settings",
        "event=settings_loaded session_id={} recovered={}",
        response.session_id,
        response.recovery.is_some()
    );
    Ok(response)
}

#[tauri::command]
pub(crate) async fn save_settings(
    app: AppHandle,
    entries: Document,
    session_id: u64,
    revision: u64,
) -> Result<(), SettingsCommandError> {
    on_worker_thread(app, move |state, path| {
        state.save(path, entries, session_id, revision)
    })
    .await
}

/// Runs a command's file work where a slow disk cannot freeze the window.
async fn on_worker_thread<T: Send + 'static>(
    app: AppHandle,
    work: impl FnOnce(&mut SettingsState, &Path) -> Result<T, SettingsCommandError> + Send + 'static,
) -> Result<T, SettingsCommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = settings_path(&app)?;
        let coordinator = app.state::<SettingsCoordinator>();
        let mut state = coordinator.lock();
        work(&mut state, &path)
    })
    .await
    .unwrap_or_else(|_| {
        // The worker crashed, and the panic handler has logged where.
        Err(SettingsCommandError::unavailable(
            "Prompter could not access its settings file.",
        ))
    })
}

/// Waits for the saves that are in progress or in the queue. The app calls this
/// when it quits, because the process does not wait for its worker threads.
pub(crate) fn finish_saves<R: Runtime>(app: &AppHandle<R>) {
    app.state::<SettingsCoordinator>().finish_saves();
}

/// Reads a text setting, or `None` when it was never written or the settings
/// cannot be read. Callers treat absence as "use the default", so a damaged
/// settings file never stops the app from starting.
pub(crate) fn read_string<R: Runtime>(app: &AppHandle<R>, key: &str) -> Option<String> {
    let path = settings_path(app).ok()?;
    let coordinator = app.state::<SettingsCoordinator>();
    let mut state = coordinator.lock();
    let value = state.read(&path).ok()?.get(key)?;
    value.as_str().map(str::to_owned)
}

/// Writes a backend-owned text setting and leaves every other key as it is.
pub(crate) fn write_backend_string<R: Runtime>(
    app: &AppHandle<R>,
    key: &str,
    value: &str,
) -> Result<(), SettingsCommandError> {
    let path = settings_path(app)?;
    app.state::<SettingsCoordinator>()
        .lock()
        .save_backend_string(&path, key, value)
}

fn settings_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, SettingsCommandError> {
    app.path()
        .app_data_dir()
        .map(|directory| directory.join(file::FILE_NAME))
        .map_err(|error| {
            log::warn!(
                target: "prompter::settings",
                "event=settings_path_failed reason={error}"
            );
            SettingsCommandError::unavailable("Prompter could not access its settings folder.")
        })
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        future::Future,
        pin::pin,
        task::{Context, Waker},
        thread,
        time::Duration,
    };

    use serde_json::json;

    use super::{test_folder::TestFolder, *};
    use crate::contract;

    fn entries(value: Value) -> Document {
        serde_json::from_value(value).expect("the test entries should be an object")
    }

    fn stored(folder: &TestFolder) -> Document {
        let (document, recovery) =
            file::read(&folder.settings(), None).expect("it should be readable");
        assert_eq!(recovery, None);
        document
    }

    /// A page that has loaded its settings, and the ID of its session.
    fn open_page(folder: &TestFolder) -> (SettingsState, u64) {
        let mut state = SettingsState::default();
        let session_id = state.load(&folder.settings()).unwrap().session_id;
        (state, session_id)
    }

    #[test]
    fn a_page_may_change_only_the_agreed_keys() {
        // The list is spelled out in the contract, so nobody widens what the
        // page can write by accident.
        assert_eq!(
            json!(ALLOWED_KEYS),
            contract::entry("values", "settingsKey")
        );
        for key in BACKEND_KEYS {
            assert!(
                !is_allowed_key(key),
                "{key} must stay out of the frontend allowlist"
            );
        }
    }

    #[test]
    fn loaded_settings_reach_the_frontend_as_agreed() {
        let folder = TestFolder::new();
        file::write(&folder.settings(), &entries(json!({"provider": "gemini"}))).unwrap();
        let mut undamaged = contract::entry("replies", "settings");
        undamaged["recovery"] = Value::Null;

        let response = SettingsState::default().load(&folder.settings()).unwrap();

        assert_eq!(json!(response), undamaged);
    }

    #[test]
    fn a_page_neither_sees_nor_changes_what_belongs_to_the_backend() {
        let folder = TestFolder::new();
        let before = entries(json!({"theme": "dark", "windowFrame": "1180x760@0,0", "new": 1}));
        file::write(&folder.settings(), &before).unwrap();
        let mut state = SettingsState::default();

        let response = state.load(&folder.settings()).unwrap();

        assert_eq!(
            serde_json::to_value(&response).unwrap(),
            json!({
                "version": 2,
                "sessionId": 1,
                "entries": {"theme": "dark"},
                "recovery": null
            })
        );
        for key in ["windowFrame", "quickCaptureShortcut", "../outside.json"] {
            let update = entries(json!({"theme": "light", key: "changed"}));
            let refused = state
                .save(&folder.settings(), update, response.session_id, 1)
                .unwrap_err();
            assert_eq!(refused.code, SettingsErrorCode::InvalidRequest, "{key}");
        }
        assert_eq!(stored(&folder), before);

        let update = entries(json!({"theme": "light"}));
        state
            .save(&folder.settings(), update, response.session_id, 1)
            .unwrap();
        assert_eq!(
            stored(&folder),
            entries(json!({"theme": "light", "windowFrame": "1180x760@0,0", "new": 1}))
        );
    }

    #[test]
    fn an_update_without_a_session_a_revision_or_content_is_refused() {
        let folder = TestFolder::new();
        let (mut state, session_id) = open_page(&folder);
        let theme = json!({"theme": "dark"});

        for (update, session_id, revision) in [
            (theme.clone(), 0, 1),
            (theme.clone(), session_id, 0),
            (json!({}), session_id, 1),
            (theme, session_id + 1, 1),
        ] {
            let refused = state
                .save(&folder.settings(), entries(update), session_id, revision)
                .unwrap_err();
            assert_eq!(refused.code, SettingsErrorCode::InvalidRequest);
        }
        assert!(stored(&folder).is_empty());
    }

    #[test]
    fn a_late_update_changes_only_the_keys_that_have_nothing_newer() {
        let folder = TestFolder::new();
        let (mut state, session_id) = open_page(&folder);
        let mut save = |update: Value, revision: u64| {
            state.save(&folder.settings(), entries(update), session_id, revision)
        };

        save(json!({"selectedInstructionId": "new"}), 2).unwrap();
        save(json!({"selectedInstructionId": "old", "presets": []}), 1).unwrap();
        save(json!({"selectedInstructionId": "older"}), 1).unwrap();

        assert_eq!(
            stored(&folder),
            entries(json!({"selectedInstructionId": "new", "presets": []}))
        );
    }

    #[test]
    fn a_failed_load_ends_the_session_of_the_previous_page() {
        let folder = TestFolder::new();
        let (mut state, previous_session) = open_page(&folder);
        // A folder in its place cannot be read like a file.
        fs::create_dir(folder.settings()).unwrap();

        assert!(state.load(&folder.settings()).is_err());

        fs::remove_dir(folder.settings()).unwrap();
        let late = entries(json!({"theme": "dark"}));
        assert!(state
            .save(&folder.settings(), late, previous_session, 9)
            .is_err());
        assert!(stored(&folder).is_empty());
    }

    #[test]
    fn a_repair_is_reported_to_the_page_once_whoever_found_the_damage() {
        let folder = TestFolder::new();
        fs::write(folder.settings(), "damaged").unwrap();
        let mut state = SettingsState::default();

        // At startup, the backend reads its own keys before any page exists.
        assert!(state.read(&folder.settings()).unwrap().is_empty());

        let first = serde_json::to_value(state.load(&folder.settings()).unwrap()).unwrap();
        assert_eq!(
            first["recovery"],
            json!({"keptAs": ["settings.damaged-1.json"], "restoredFrom": "defaults"})
        );
        assert_eq!(state.load(&folder.settings()).unwrap().recovery, None);
    }

    #[test]
    fn a_native_setting_leaves_the_others_as_they_are() {
        let folder = TestFolder::new();
        let mut before = entries(json!({"presets": ["mine"], "theme": "dark", "new": 1}));
        file::write(&folder.settings(), &before).unwrap();

        SettingsState::default()
            .save_backend_string(&folder.settings(), WINDOW_FRAME_KEY, "1180x760@0,0")
            .unwrap();

        before.insert(WINDOW_FRAME_KEY.into(), "1180x760@0,0".into());
        assert_eq!(stored(&folder), before);
    }

    #[test]
    fn damage_while_the_app_runs_loses_nothing() {
        let folder = TestFolder::new();
        let path = folder.settings();
        let (mut state, session_id) = open_page(&folder);
        for (presets, revision) in [("older", 1), ("newest", 2)] {
            let update = entries(json!({"presets": presets}));
            state.save(&path, update, session_id, revision).unwrap();
        }

        // The backup has only the older presets now.
        fs::write(&path, "damaged").unwrap();
        state
            .save_backend_string(&path, WINDOW_FRAME_KEY, "1180x760@0,0")
            .unwrap();
        fs::remove_file(&path).unwrap();
        let update = entries(json!({"theme": "dark"}));
        state.save(&path, update, session_id, 3).unwrap();

        assert_eq!(
            stored(&folder),
            entries(json!({
                "presets": "newest",
                "theme": "dark",
                "windowFrame": "1180x760@0,0"
            }))
        );
        let kept = ("settings.damaged-1.json".into(), "damaged".into());
        assert!(folder.files().contains(&kept));
    }

    #[test]
    fn a_crash_before_the_next_save_does_not_hide_the_damage() {
        let folder = TestFolder::new();
        let path = folder.settings();
        let (mut state, session_id) = open_page(&folder);
        for (presets, revision) in [("older", 1), ("newest", 2)] {
            let update = entries(json!({"presets": presets}));
            state.save(&path, update, session_id, revision).unwrap();
        }

        fs::write(&path, "damaged").unwrap();
        let reloaded = state.load(&path).unwrap();
        let after_the_crash = SettingsState::default().load(&path).unwrap();

        assert_eq!(reloaded.entries, entries(json!({"presets": "newest"})));
        assert_eq!(reloaded.recovery, None);
        assert_eq!(
            after_the_crash.entries,
            entries(json!({"presets": "older"}))
        );
        assert_eq!(
            json!(after_the_crash.recovery),
            json!({"keptAs": ["settings.damaged-1.json"], "restoredFrom": "backup"})
        );
    }

    #[test]
    fn quitting_waits_for_every_save_that_asked_first() {
        let coordinator = SettingsCoordinator::default();
        let running = coordinator.lock();
        let mut queued = pin!(coordinator.state.lock());
        let mut context = Context::from_waker(Waker::noop());
        assert!(queued.as_mut().poll(&mut context).is_pending());

        let has_waited = thread::scope(|scope| {
            let quitting = scope.spawn(|| coordinator.finish_saves());
            let is_waiting = || {
                thread::sleep(Duration::from_millis(50));
                !quitting.is_finished()
            };
            let for_the_running_one = is_waiting();
            drop(running);
            let for_the_queued_one = is_waiting();
            // The queued save gets its turn and ends at once.
            let _ = queued.as_mut().poll(&mut context);
            [for_the_running_one, for_the_queued_one]
        });

        assert_eq!(has_waited, [true, true]);
    }

    #[test]
    fn a_crashed_thread_does_not_lock_the_settings() {
        let coordinator = SettingsCoordinator::default();

        let crashed = thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _state = coordinator.lock();
                    panic!("this thread crashes on purpose");
                })
                .join()
        });

        assert!(crashed.is_err());
        assert_eq!(coordinator.lock().active_session_id, 0);
    }
}
