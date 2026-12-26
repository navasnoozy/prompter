mod accessibility;
mod macos;
mod model;
mod service;
mod shortcut;

use std::{
    collections::{HashSet, VecDeque},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, RwLock,
    },
    thread,
    time::{Duration, Instant},
};

use log::{error, info, warn};
use tauri::{plugin::TauriPlugin, AppHandle, Emitter, ExitRequestApi, Manager, Runtime, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutEvent, ShortcutState};

use crate::{
    app_lifecycle::{self, ActivationSource},
    platform, settings, MAIN_WINDOW_LABEL,
};

use self::{
    macos::MacCaptureBackend,
    model::{
        CaptureCommandError, CaptureErrorCode, CaptureOutcome, CaptureReadyEvent, CaptureWarning,
        CaptureWarningCode, ClipboardTextPayload, PermissionState, QuickCaptureStatus,
        ShortcutDescriptor, ShortcutRegistrationState, CONTRACT_VERSION,
    },
    service::{capture_selection, map_backend_failure, validate_text, CapturePermissions},
    shortcut::ResolvedShortcut,
};

const READY_EVENT: &str = "prompter://quick-capture-ready";
const MAX_PENDING_OUTCOMES: usize = 8;
const EXIT_WAIT_TIMEOUT: Duration = Duration::from_secs(3);
const EXIT_WAIT_POLL: Duration = Duration::from_millis(10);

#[derive(Debug, Default)]
struct CaptureState {
    in_progress: bool,
    shutting_down: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureBlocked {
    Busy,
    ShuttingDown,
}

pub(crate) struct QuickCaptureCoordinator {
    /// The combination the app currently intends to own. Always a resolved
    /// value, so nothing downstream has to re-validate it.
    shortcut: RwLock<ResolvedShortcut>,
    registration: RwLock<ShortcutRegistrationState>,
    /// Serializes every registration change so two rebinds cannot interleave
    /// and leave the manager bound to one combination and the state to another.
    registration_gate: Mutex<()>,
    capture_state: Arc<Mutex<CaptureState>>,
    exit_waiter_started: AtomicBool,
    request_sequence: AtomicU64,
    pending_outcomes: Mutex<VecDeque<CaptureOutcome>>,
}

impl Default for QuickCaptureCoordinator {
    fn default() -> Self {
        Self {
            shortcut: RwLock::new(shortcut::default_resolved()),
            registration: RwLock::new(ShortcutRegistrationState::Unavailable),
            registration_gate: Mutex::new(()),
            capture_state: Arc::new(Mutex::new(CaptureState::default())),
            exit_waiter_started: AtomicBool::new(false),
            request_sequence: AtomicU64::new(1),
            pending_outcomes: Mutex::new(VecDeque::new()),
        }
    }
}

impl QuickCaptureCoordinator {
    fn shortcut(&self) -> ResolvedShortcut {
        self.shortcut
            .read()
            .map(|value| value.clone())
            .unwrap_or_else(|poisoned| poisoned.into_inner().clone())
    }

    fn set_shortcut(&self, value: ResolvedShortcut) {
        match self.shortcut.write() {
            Ok(mut shortcut) => *shortcut = value,
            Err(poisoned) => *poisoned.into_inner() = value,
        }
    }

    fn descriptor(&self) -> ShortcutDescriptor {
        let resolved = self.shortcut();
        ShortcutDescriptor {
            accelerator: resolved.accelerator,
            display: resolved.display,
        }
    }

    fn registration(&self) -> ShortcutRegistrationState {
        *self
            .registration
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn set_registration(&self, value: ShortcutRegistrationState) {
        match self.registration.write() {
            Ok(mut registration) => *registration = value,
            Err(poisoned) => *poisoned.into_inner() = value,
        }
    }

    fn try_begin_capture(&self) -> Result<CaptureLease, CaptureBlocked> {
        let mut state = self
            .capture_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.shutting_down {
            return Err(CaptureBlocked::ShuttingDown);
        }
        if state.in_progress {
            return Err(CaptureBlocked::Busy);
        }
        state.in_progress = true;
        Ok(CaptureLease {
            capture_state: Arc::clone(&self.capture_state),
        })
    }

    fn begin_shutdown(&self) -> bool {
        let mut state = self
            .capture_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.shutting_down = true;
        state.in_progress
    }

    fn capture_in_progress(&self) -> bool {
        self.capture_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .in_progress
    }

    fn next_request_id(&self) -> String {
        let sequence = self.request_sequence.fetch_add(1, Ordering::Relaxed);
        format!("capture-{sequence}")
    }

    fn push_outcome(&self, outcome: CaptureOutcome) {
        let mut outcomes = self
            .pending_outcomes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if outcomes.len() == MAX_PENDING_OUTCOMES {
            outcomes.pop_front();
            warn!(
                target: "prompter::quick_capture",
                "event=outcome_queue_overflow action=dropped_oldest"
            );
        }
        outcomes.push_back(outcome);
    }

    fn pending_outcomes(&self) -> Vec<CaptureOutcome> {
        self.pending_outcomes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    fn acknowledge_outcomes(&self, request_ids: &HashSet<&str>) {
        let mut outcomes = self
            .pending_outcomes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        outcomes.retain(|outcome| !request_ids.contains(outcome.request_id()));
    }
}

#[derive(Debug)]
struct CaptureLease {
    capture_state: Arc<Mutex<CaptureState>>,
}

impl Drop for CaptureLease {
    fn drop(&mut self) {
        self.capture_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .in_progress = false;
    }
}

pub(crate) fn shortcut_plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri_plugin_global_shortcut::Builder::new().build()
}

pub(crate) fn initialize<R: Runtime>(app: &AppHandle<R>) {
    // Loaded before registering, and independently of the webview: Quick
    // Capture has to work from a cold start with the window still hidden.
    let configured = load_configured_shortcut(app);
    app.state::<QuickCaptureCoordinator>()
        .set_shortcut(configured);

    let status = register_shortcut(app);
    // `scripts/check-app.sh` waits for this event.
    info!(
        target: "prompter::quick_capture",
        "event=shortcut_registration state={:?} accelerator={} permission={:?} accessibility={:?}",
        status.registration,
        status.shortcut.accelerator,
        status.permission,
        status.accessibility
    );
}

/// A stored accelerator is untrusted on the way back in — the file is
/// user-writable and may predate the current contract. Anything that no longer
/// resolves degrades to the default rather than leaving the app with no
/// shortcut at all.
fn load_configured_shortcut<R: Runtime>(app: &AppHandle<R>) -> ResolvedShortcut {
    let Some(stored) = settings::read_string(app, settings::QUICK_CAPTURE_SHORTCUT_KEY) else {
        return shortcut::default_resolved();
    };

    shortcut::resolve(&stored).unwrap_or_else(|rejection| {
        warn!(
            target: "prompter::quick_capture",
            "event=stored_shortcut_rejected reason={rejection:?} action=fell_back_to_default"
        );
        shortcut::default_resolved()
    })
}

/// Makes one change to the registration at a time, and then brings the menu bar
/// up to date, whether the change worked or not.
fn change_registration<R: Runtime, T>(
    app: &AppHandle<R>,
    change: impl FnOnce(&QuickCaptureCoordinator) -> T,
) -> T {
    let coordinator = app.state::<QuickCaptureCoordinator>();
    let gate = coordinator
        .registration_gate
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let result = change(&coordinator);
    // Changing a menu waits for the main thread, and that may wait for the gate.
    drop(gate);

    app_lifecycle::set_tray_shortcut_text(
        app,
        &menu_bar_text(&coordinator.descriptor(), coordinator.registration()),
    );
    result
}

fn menu_bar_text(shortcut: &ShortcutDescriptor, registration: ShortcutRegistrationState) -> String {
    match registration {
        ShortcutRegistrationState::Registered => format!("Quick Capture: {}", shortcut.display),
        ShortcutRegistrationState::Unavailable => "Quick Capture: shortcut unavailable".into(),
    }
}

fn register_shortcut<R: Runtime>(app: &AppHandle<R>) -> QuickCaptureStatus {
    change_registration(app, |coordinator| {
        let registration = bind(app, coordinator.shortcut().shortcut);
        coordinator.set_registration(registration);
        current_status(coordinator)
    })
}

/// Claims a combination with the OS. Idempotent: one Prompter already holds is
/// reported as registered instead of being claimed twice.
///
/// Call it only within `change_registration`.
fn bind<R: Runtime>(
    app: &AppHandle<R>,
    shortcut: tauri_plugin_global_shortcut::Shortcut,
) -> ShortcutRegistrationState {
    let shortcut_manager = app.global_shortcut();
    if shortcut_manager.is_registered(shortcut) {
        return ShortcutRegistrationState::Registered;
    }

    match shortcut_manager.on_shortcut(shortcut, handle_shortcut::<R>) {
        Ok(()) => ShortcutRegistrationState::Registered,
        Err(registration_error) => {
            warn!(
                target: "prompter::quick_capture",
                "event=shortcut_registration_failed reason={registration_error}"
            );
            ShortcutRegistrationState::Unavailable
        }
    }
}

/// Moves Quick Capture onto `next`, keeping the OS registration, the in-memory
/// state, and the settings file in agreement. Every failure path restores the
/// previous combination, so a rejected change never costs the user the
/// shortcut they already had.
///
/// Call it only within `change_registration`.
fn apply_shortcut<R: Runtime>(
    app: &AppHandle<R>,
    coordinator: &QuickCaptureCoordinator,
    next: ResolvedShortcut,
) -> Result<QuickCaptureStatus, CaptureCommandError> {
    let previous = coordinator.shortcut();
    if previous == next && coordinator.registration() == ShortcutRegistrationState::Registered {
        return Ok(current_status(coordinator));
    }

    // Release the old combination first: leaving it bound would keep firing
    // captures, and re-choosing it would then collide with itself.
    let _ = app.global_shortcut().unregister(previous.shortcut);

    if bind(app, next.shortcut) == ShortcutRegistrationState::Unavailable {
        restore(app, coordinator, previous);
        return Err(CaptureCommandError::new(
            CaptureErrorCode::ShortcutUnavailable,
        ));
    }

    if let Err(persist_error) =
        settings::write_backend_string(app, settings::QUICK_CAPTURE_SHORTCUT_KEY, &next.accelerator)
    {
        // Accepting a choice that silently reverts on the next launch is worse
        // than refusing it, so the successful registration is undone.
        warn!(
            target: "prompter::quick_capture",
            "event=shortcut_persist_failed reason={persist_error:?}"
        );
        let _ = app.global_shortcut().unregister(next.shortcut);
        restore(app, coordinator, previous);
        return Err(CaptureCommandError::new(CaptureErrorCode::Internal));
    }

    info!(
        target: "prompter::quick_capture",
        "event=shortcut_changed from={} to={}",
        previous.accelerator,
        next.accelerator
    );
    coordinator.set_shortcut(next);
    coordinator.set_registration(ShortcutRegistrationState::Registered);
    Ok(current_status(coordinator))
}

/// Puts the previous combination back after a failed change. Re-registration
/// can itself fail, which is recorded as `Unavailable` so the status stays
/// truthful and the existing retry affordance appears.
fn restore<R: Runtime>(
    app: &AppHandle<R>,
    coordinator: &QuickCaptureCoordinator,
    previous: ResolvedShortcut,
) {
    let registration = bind(app, previous.shortcut);
    coordinator.set_shortcut(previous);
    coordinator.set_registration(registration);
}

fn handle_shortcut<R: Runtime>(
    app: &AppHandle<R>,
    _shortcut: &tauri_plugin_global_shortcut::Shortcut,
    event: ShortcutEvent,
) {
    if event.state != ShortcutState::Released {
        return;
    }

    let coordinator = app.state::<QuickCaptureCoordinator>();
    let lease = match coordinator.try_begin_capture() {
        Ok(lease) => lease,
        Err(CaptureBlocked::Busy) => {
            info!(
                target: "prompter::quick_capture",
                "event=capture_coalesced reason=already_in_progress"
            );
            return;
        }
        Err(CaptureBlocked::ShuttingDown) => {
            info!(
                target: "prompter::quick_capture",
                "event=capture_ignored reason=application_shutting_down"
            );
            return;
        }
    };

    let app = app.clone();
    if let Err(spawn_error) = thread::Builder::new()
        .name("prompter-quick-capture".into())
        .spawn(move || {
            // AppKit/Foundation may return autoreleased objects on this raw
            // worker thread, especially while materializing rich pasteboard
            // data. Drain them after every capture instead of accumulating
            // them for the lifetime of the process.
            objc2::rc::autoreleasepool(|_| process_capture(app, lease));
        })
    {
        error!(
            target: "prompter::quick_capture",
            "event=capture_worker_spawn_failed reason={spawn_error}"
        );
    }
}

fn process_capture<R: Runtime>(app: AppHandle<R>, _lease: CaptureLease) {
    let coordinator = app.state::<QuickCaptureCoordinator>();
    let request_id = coordinator.next_request_id();
    let started = Instant::now();
    let result = capture_selection(&MacCaptureBackend);

    let mut window_warning = None;
    if let Err(window_error) =
        app_lifecycle::request_activation(&app, ActivationSource::QuickCapture)
    {
        warn!(
            target: "prompter::quick_capture",
            "event=window_reveal_failed request_id={request_id} reason={window_error}"
        );
        window_warning = Some(CaptureWarningCode::WindowUnavailable);
    }
    if result.is_ok() {
        // The text goes to Prompter's own page, and so should the typing.
        platform::focus_interface(&app);
    }

    let duration_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
    // `scripts/check-app.sh` waits for `event=capture_completed`.
    let outcome = match result {
        Ok(captured) => {
            let mut warnings = Vec::with_capacity(2);
            if let Some(warning) = captured.warning {
                warnings.push(CaptureWarning::from(warning));
            }
            if let Some(warning) = window_warning {
                warnings.push(CaptureWarning::from(warning));
            }
            info!(
                target: "prompter::quick_capture",
                "event=capture_completed request_id={request_id} outcome=success duration_ms={duration_ms} warning_count={}",
                warnings.len()
            );
            CaptureOutcome::Success {
                version: CONTRACT_VERSION,
                request_id: request_id.clone(),
                text: captured.text,
                warnings,
                duration_ms,
            }
        }
        Err(code) => {
            let permissions = MacCaptureBackend::permission_state();
            warn!(
                target: "prompter::quick_capture",
                "event=capture_completed request_id={request_id} outcome=failure code={code:?} duration_ms={duration_ms} post_event={} accessibility={}",
                permissions.post_event,
                permissions.accessibility
            );
            CaptureOutcome::Failure {
                version: CONTRACT_VERSION,
                request_id: request_id.clone(),
                code,
                message: code.user_message().to_string(),
                permission: permission_state(permissions.post_event),
                accessibility: permission_state(permissions.accessibility),
                duration_ms,
            }
        }
    };

    coordinator.push_outcome(outcome);
    let event = CaptureReadyEvent {
        version: CONTRACT_VERSION,
        request_id,
    };
    if let Err(emit_error) = app.emit_to(MAIN_WINDOW_LABEL, READY_EVENT, event) {
        warn!(
            target: "prompter::quick_capture",
            "event=capture_notification_failed reason={emit_error} delivery=pending_queue"
        );
    }
}

fn permission_state(granted: bool) -> PermissionState {
    if granted {
        PermissionState::Granted
    } else {
        PermissionState::Required
    }
}

fn status_for(
    coordinator: &QuickCaptureCoordinator,
    permissions: CapturePermissions,
) -> QuickCaptureStatus {
    QuickCaptureStatus::new(
        coordinator.descriptor(),
        coordinator.registration(),
        permission_state(permissions.post_event),
        permission_state(permissions.accessibility),
    )
}

fn current_status(coordinator: &QuickCaptureCoordinator) -> QuickCaptureStatus {
    status_for(coordinator, MacCaptureBackend::permission_state())
}

#[tauri::command]
pub(crate) fn get_quick_capture_status(
    coordinator: State<'_, QuickCaptureCoordinator>,
) -> QuickCaptureStatus {
    current_status(&coordinator)
}

#[tauri::command]
pub(crate) fn request_quick_capture_permission(
    coordinator: State<'_, QuickCaptureCoordinator>,
) -> QuickCaptureStatus {
    let permissions = MacCaptureBackend::request_permission();
    info!(
        target: "prompter::quick_capture",
        "event=permission_request post_event={} accessibility={}",
        permissions.post_event,
        permissions.accessibility
    );
    status_for(&coordinator, permissions)
}

#[tauri::command]
pub(crate) fn open_quick_capture_settings() -> Result<(), CaptureCommandError> {
    MacCaptureBackend::open_accessibility_settings()
        .map_err(|_| CaptureCommandError::new(CaptureErrorCode::Internal))
}

#[tauri::command]
pub(crate) fn retry_quick_capture_registration<R: Runtime>(
    app: AppHandle<R>,
) -> QuickCaptureStatus {
    register_shortcut(&app)
}

#[tauri::command]
pub(crate) fn set_quick_capture_shortcut<R: Runtime>(
    app: AppHandle<R>,
    accelerator: String,
) -> Result<QuickCaptureStatus, CaptureCommandError> {
    // The webview is not trusted to have validated this. A well-behaved
    // recorder only ever sends resolvable combinations, so a rejection here
    // means a bug or a tampered caller, and is logged as such.
    let resolved = shortcut::resolve(&accelerator).map_err(|rejection| {
        warn!(
            target: "prompter::quick_capture",
            "event=shortcut_rejected reason={rejection:?}"
        );
        CaptureCommandError::new(CaptureErrorCode::ShortcutInvalid)
    })?;

    change_registration(&app, |coordinator| {
        apply_shortcut(&app, coordinator, resolved)
    })
}

#[tauri::command]
pub(crate) fn reset_quick_capture_shortcut<R: Runtime>(
    app: AppHandle<R>,
) -> Result<QuickCaptureStatus, CaptureCommandError> {
    change_registration(&app, |coordinator| {
        apply_shortcut(&app, coordinator, shortcut::default_resolved())
    })
}

#[tauri::command]
pub(crate) fn read_clipboard_text() -> Result<ClipboardTextPayload, CaptureCommandError> {
    let text = MacCaptureBackend::read_current_text()
        .map_err(map_backend_failure)
        .map_err(CaptureCommandError::new)?;
    let text = validate_text(text).map_err(CaptureCommandError::new)?;
    Ok(ClipboardTextPayload {
        version: CONTRACT_VERSION,
        text,
    })
}

#[tauri::command]
pub(crate) fn list_quick_capture_outcomes(
    coordinator: State<'_, QuickCaptureCoordinator>,
) -> Vec<CaptureOutcome> {
    coordinator.pending_outcomes()
}

#[tauri::command]
pub(crate) fn acknowledge_quick_capture_outcomes(
    coordinator: State<'_, QuickCaptureCoordinator>,
    request_ids: Vec<String>,
) -> Result<(), CaptureCommandError> {
    if request_ids.is_empty()
        || request_ids.len() > MAX_PENDING_OUTCOMES
        || request_ids.iter().any(|request_id| {
            let sequence = request_id.strip_prefix("capture-");
            request_id.len() > 64
                || sequence.is_none_or(str::is_empty)
                || !sequence.is_some_and(|value| value.bytes().all(|byte| byte.is_ascii_digit()))
        })
    {
        return Err(CaptureCommandError::new(CaptureErrorCode::InvalidRequest));
    }

    let request_ids = request_ids.iter().map(String::as_str).collect();
    coordinator.acknowledge_outcomes(&request_ids);
    Ok(())
}

pub(crate) fn defer_exit_if_capturing<R: Runtime>(app: &AppHandle<R>) -> bool {
    let coordinator = app.state::<QuickCaptureCoordinator>();
    if !coordinator.begin_shutdown() {
        info!(
            target: "prompter::lifecycle",
            "event=quit outcome=proceed capture_in_progress=false"
        );
        return false;
    }

    if coordinator.exit_waiter_started.swap(true, Ordering::AcqRel) {
        return true;
    }

    let app_handle = app.clone();
    match thread::Builder::new()
        .name("prompter-exit-waiter".into())
        .spawn(move || {
            let started = Instant::now();
            let mut slow_capture_logged = false;
            loop {
                if !app_handle
                    .state::<QuickCaptureCoordinator>()
                    .capture_in_progress()
                {
                    info!(
                        target: "prompter::lifecycle",
                        "event=quit outcome=deferred_then_proceed duration_ms={}",
                        started.elapsed().as_millis()
                    );
                    app_handle.exit(0);
                    return;
                }
                if !slow_capture_logged && started.elapsed() >= EXIT_WAIT_TIMEOUT {
                    slow_capture_logged = true;
                    warn!(
                        target: "prompter::lifecycle",
                        "event=quit outcome=still_waiting_for_clipboard_safety duration_ms={}",
                        started.elapsed().as_millis()
                    );
                }
                thread::sleep(EXIT_WAIT_POLL);
            }
        }) {
        Ok(_) => {
            info!(
                target: "prompter::lifecycle",
                "event=quit outcome=deferred capture_in_progress=true"
            );
            true
        }
        Err(error) => {
            coordinator
                .exit_waiter_started
                .store(false, Ordering::Release);
            error!(
                target: "prompter::lifecycle",
                "event=quit outcome=waiter_spawn_failed action=prevent_exit reason={error}"
            );
            // Failing to create the helper thread must never terminate an
            // active clipboard transaction. A later quit request can retry.
            true
        }
    }
}

pub(crate) fn handle_exit_requested<R: Runtime>(app: &AppHandle<R>, api: &ExitRequestApi) {
    if defer_exit_if_capturing(app) {
        api.prevent_exit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract;

    /// The example holds the default shortcut, which the frontend shows until
    /// it has received a status.
    #[test]
    fn the_status_and_the_signal_reach_the_frontend_as_agreed() {
        let coordinator = QuickCaptureCoordinator::default();
        coordinator.set_registration(ShortcutRegistrationState::Registered);
        let status = status_for(
            &coordinator,
            CapturePermissions {
                post_event: true,
                accessibility: false,
            },
        );

        assert_eq!(
            serde_json::json!(status),
            contract::entry("replies", "quickCaptureStatus")
        );
        assert_eq!(
            serde_json::json!(CaptureReadyEvent {
                version: CONTRACT_VERSION,
                request_id: "capture-1".into(),
            }),
            contract::entry("events", READY_EVENT)
        );
    }

    #[test]
    fn a_fresh_coordinator_reports_the_default_shortcut_as_not_yet_registered() {
        // Startup order matters: the status is readable before the shortcut has
        // been claimed, and it must not claim to be registered until it is.
        let coordinator = QuickCaptureCoordinator::default();

        assert_eq!(coordinator.descriptor().accelerator, "shift+super+KeyP");
        assert_eq!(coordinator.descriptor().display, "⇧ ⌘ P");
        assert_eq!(
            coordinator.registration(),
            ShortcutRegistrationState::Unavailable
        );
    }

    #[test]
    fn the_reported_descriptor_follows_the_shortcut_the_coordinator_holds() {
        let coordinator = QuickCaptureCoordinator::default();
        let chosen = shortcut::resolve("Control+Alt+KeyJ").expect("should resolve");

        coordinator.set_shortcut(chosen.clone());

        let descriptor = coordinator.descriptor();
        assert_eq!(descriptor.accelerator, chosen.accelerator);
        assert_eq!(descriptor.display, "⌃ ⌥ J");
        assert_eq!(
            status_for(
                &coordinator,
                CapturePermissions {
                    post_event: true,
                    accessibility: true,
                },
            )
            .shortcut,
            descriptor
        );
    }

    #[test]
    fn the_menu_bar_names_the_shortcut_only_while_it_works() {
        let shortcut = ShortcutDescriptor {
            accelerator: "control+alt+KeyJ".into(),
            display: "⌃ ⌥ J".into(),
        };

        assert_eq!(
            menu_bar_text(&shortcut, ShortcutRegistrationState::Registered),
            "Quick Capture: ⌃ ⌥ J"
        );
        assert_eq!(
            menu_bar_text(&shortcut, ShortcutRegistrationState::Unavailable),
            "Quick Capture: shortcut unavailable"
        );
    }

    #[test]
    fn capture_gate_coalesces_and_recovers() {
        let coordinator = QuickCaptureCoordinator::default();
        let lease = coordinator
            .try_begin_capture()
            .expect("first capture should acquire the gate");

        assert_eq!(
            coordinator
                .try_begin_capture()
                .expect_err("capture must coalesce"),
            CaptureBlocked::Busy
        );
        drop(lease);
        assert!(coordinator.try_begin_capture().is_ok());
    }

    #[test]
    fn shutdown_rejects_new_captures_and_reports_active_work() {
        let coordinator = QuickCaptureCoordinator::default();
        let lease = coordinator
            .try_begin_capture()
            .expect("capture should start before shutdown");

        assert!(coordinator.begin_shutdown());
        assert_eq!(
            coordinator
                .try_begin_capture()
                .expect_err("shutdown must reject captures"),
            CaptureBlocked::ShuttingDown
        );
        drop(lease);
        assert!(!coordinator.capture_in_progress());
    }

    #[test]
    fn pending_outcomes_are_bounded_and_keep_the_latest_results() {
        let coordinator = QuickCaptureCoordinator::default();
        for index in 0..(MAX_PENDING_OUTCOMES + 2) {
            coordinator.push_outcome(CaptureOutcome::Failure {
                version: CONTRACT_VERSION,
                request_id: format!("capture-{index}"),
                code: CaptureErrorCode::Internal,
                message: "failure".into(),
                permission: PermissionState::Granted,
                accessibility: PermissionState::Granted,
                duration_ms: 0,
            });
        }

        let outcomes = coordinator.pending_outcomes();

        assert_eq!(outcomes.len(), MAX_PENDING_OUTCOMES);
        assert_eq!(outcomes[0].request_id(), "capture-2");
        assert_eq!(
            outcomes.last().map(CaptureOutcome::request_id),
            Some("capture-9")
        );
        assert_eq!(coordinator.pending_outcomes(), outcomes);

        let acknowledged = outcomes.iter().map(CaptureOutcome::request_id).collect();
        coordinator.acknowledge_outcomes(&acknowledged);
        assert!(coordinator.pending_outcomes().is_empty());
    }
}
