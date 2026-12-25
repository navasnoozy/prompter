//! What each provider pane is doing: which generation of it is open, whether
//! its page is loading, and which prompt still waits for the page's answer.
//!
//! Commands, WebKit's change notifications and the page's answers meet here
//! from different threads. One lock guards one entry per pane, so none of them
//! ever sees half of a change.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

use serde::Serialize;
use tokio::sync::{Mutex as AsyncMutex, MutexGuard as AsyncMutexGuard};

use super::{
    config::Provider,
    error::{ProviderCommandError, ProviderErrorCode},
};
use crate::platform::NativeNavigationSnapshot;

const NAVIGATION_CONTRACT_VERSION: u8 = 1;

/// What the frontend is told about a pane. It never contains an address or a
/// title.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProviderNavigationState {
    version: u8,
    provider: Provider,
    /// Grows with every pane that is created, so a click or an answer meant for
    /// a pane that was replaced can be told apart.
    pub(super) generation: u64,
    /// Grows with every change, so the frontend can order what it receives.
    revision: u64,
    available: bool,
    can_go_back: bool,
    can_go_forward: bool,
    is_loading: bool,
}

#[derive(Default)]
pub(crate) struct ProviderPanes {
    /// Held by a command for as long as it creates, replaces, shows or fills a
    /// pane. Only such a command opens or retires one.
    operation: AsyncMutex<()>,
    registry: Mutex<Registry>,
}

#[derive(Default)]
struct Registry {
    last_generation: u64,
    panes: HashMap<Provider, Pane>,
}

struct Pane {
    generation: u64,
    revision: u64,
    /// `None` once the pane is closed: nothing can load or wait there any more.
    open: Option<OpenPane>,
}

struct OpenPane {
    navigation: NativeNavigationSnapshot,
    /// The placement whose answer the page still owes.
    pending_request: Option<String>,
}

impl Pane {
    fn state(&self, provider: Provider) -> ProviderNavigationState {
        let navigation = self.open.as_ref().map(|open| open.navigation);
        ProviderNavigationState {
            version: NAVIGATION_CONTRACT_VERSION,
            provider,
            generation: self.generation,
            revision: self.revision,
            available: navigation.is_some(),
            can_go_back: navigation.is_some_and(|page| page.can_go_back),
            can_go_forward: navigation.is_some_and(|page| page.can_go_forward),
            is_loading: navigation.is_some_and(|page| page.is_loading),
        }
    }
}

impl Registry {
    fn open_pane(&mut self, provider: Provider) -> Option<&mut OpenPane> {
        self.panes.get_mut(&provider)?.open.as_mut()
    }
}

impl ProviderPanes {
    /// Waits until no other command works on a pane.
    pub(super) async fn begin_operation(&self) -> AsyncMutexGuard<'_, ()> {
        self.operation.lock().await
    }

    fn registry(&self) -> MutexGuard<'_, Registry> {
        self.registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Records a pane that was just created, in place of any earlier one.
    pub(super) fn open(&self, provider: Provider) -> ProviderNavigationState {
        let mut registry = self.registry();
        registry.last_generation += 1;
        let pane = Pane {
            generation: registry.last_generation,
            revision: 1,
            open: Some(OpenPane {
                // A new WKWebView starts to load at once. WebKit's first report
                // replaces this assumption.
                navigation: NativeNavigationSnapshot {
                    can_go_back: false,
                    can_go_forward: false,
                    is_loading: true,
                },
                pending_request: None,
            }),
        };
        let state = pane.state(provider);
        registry.panes.insert(provider, pane);
        state
    }

    /// Records that a pane is about to be closed. Returns the final state, or
    /// `None` if no pane was open.
    pub(super) fn retire(&self, provider: Provider) -> Option<ProviderNavigationState> {
        let mut registry = self.registry();
        let pane = registry.panes.get_mut(&provider)?;
        pane.open.take()?;
        pane.revision += 1;
        Some(pane.state(provider))
    }

    /// Takes over what WebKit reports, the only source for loading and history.
    /// Returns the new state, or `None` if nothing changed or the report comes
    /// from a pane that was replaced or closed.
    pub(super) fn observe(
        &self,
        provider: Provider,
        generation: u64,
        navigation: NativeNavigationSnapshot,
    ) -> Option<ProviderNavigationState> {
        let mut registry = self.registry();
        let pane = registry
            .panes
            .get_mut(&provider)
            .filter(|pane| pane.generation == generation)?;
        let open = pane.open.as_mut()?;
        if open.navigation == navigation {
            return None;
        }
        open.navigation = navigation;
        pane.revision += 1;
        Some(pane.state(provider))
    }

    pub(super) fn state(&self, provider: Provider) -> ProviderNavigationState {
        self.registry().panes.get(&provider).map_or(
            ProviderNavigationState {
                version: NAVIGATION_CONTRACT_VERSION,
                provider,
                generation: 0,
                revision: 0,
                available: false,
                can_go_back: false,
                can_go_forward: false,
                is_loading: false,
            },
            |pane| pane.state(provider),
        )
    }

    /// The generation of the open pane, or `None` if there is none.
    pub(super) fn open_generation(&self, provider: Provider) -> Option<u64> {
        self.registry()
            .panes
            .get(&provider)
            .filter(|pane| pane.open.is_some())
            .map(|pane| pane.generation)
    }

    /// Claims the page for a placement, unless it is still loading. A newer
    /// placement replaces an older one: answers carry their request ID, so an
    /// abandoned request stops matching and never blocks the next.
    pub(super) fn begin_request(
        &self,
        provider: Provider,
        request_id: &str,
    ) -> Result<(), ProviderCommandError> {
        let mut registry = self.registry();
        let open = registry.open_pane(provider).ok_or_else(|| {
            ProviderCommandError::new(
                ProviderErrorCode::NavigationBlocked,
                "The provider browser is still initializing. Reopen it and try again.",
            )
        })?;
        if open.navigation.is_loading {
            return Err(ProviderCommandError::new(
                ProviderErrorCode::NavigationBlocked,
                "Wait for the provider page to finish loading before placing the prompt.",
            ));
        }
        open.pending_request = Some(request_id.to_owned());
        Ok(())
    }

    /// Ends a placement because the page answered or never received it. Returns
    /// whether it was the one in progress; if not, the answer is stale.
    pub(super) fn end_request(&self, provider: Provider, request_id: &str) -> bool {
        self.registry()
            .open_pane(provider)
            .and_then(|open| {
                open.pending_request
                    .take_if(|pending| pending.as_str() == request_id)
            })
            .is_some()
    }

    /// Drops whichever placement is in progress, because the page that would
    /// answer it is about to be replaced.
    pub(super) fn abandon_request(&self, provider: Provider) {
        if let Some(open) = self.registry().open_pane(provider) {
            open.pending_request = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOADING: NativeNavigationSnapshot = NativeNavigationSnapshot {
        can_go_back: false,
        can_go_forward: false,
        is_loading: true,
    };
    const LOADED: NativeNavigationSnapshot = NativeNavigationSnapshot {
        can_go_back: true,
        can_go_forward: false,
        is_loading: false,
    };

    /// A pane whose first page has finished loading, and its generation.
    fn loaded_pane() -> (ProviderPanes, u64) {
        let panes = ProviderPanes::default();
        let generation = panes.open(Provider::Chatgpt).generation;
        panes.observe(Provider::Chatgpt, generation, LOADED);
        (panes, generation)
    }

    #[test]
    fn the_reported_state_is_versioned_and_contains_no_location_data() {
        let state = ProviderPanes::default().open(Provider::Chatgpt);

        assert_eq!(
            serde_json::to_value(state).unwrap(),
            serde_json::json!({
                "version": 1,
                "provider": "chatgpt",
                "generation": 1,
                "revision": 1,
                "available": true,
                "canGoBack": false,
                "canGoForward": false,
                "isLoading": true
            })
        );
    }

    #[test]
    fn only_changes_from_the_open_pane_are_reported() {
        let panes = ProviderPanes::default();
        let first = panes.open(Provider::Chatgpt);
        assert_eq!(
            panes.observe(Provider::Chatgpt, first.generation, LOADING),
            None
        );

        let loaded = panes
            .observe(Provider::Chatgpt, first.generation, LOADED)
            .unwrap();
        assert_eq!(loaded.revision, 2);
        assert!(loaded.can_go_back);
        assert_eq!(panes.state(Provider::Chatgpt), loaded);

        let replacement = panes.open(Provider::Chatgpt);
        assert!(replacement.generation > first.generation);
        assert_eq!(
            panes.observe(Provider::Chatgpt, first.generation, LOADED),
            None
        );
        assert_eq!(panes.state(Provider::Chatgpt), replacement);
    }

    #[test]
    fn a_closed_pane_neither_loads_nor_waits_nor_changes() {
        let (panes, generation) = loaded_pane();
        panes.begin_request(Provider::Chatgpt, "request-1").unwrap();

        let closed = panes.retire(Provider::Chatgpt).unwrap();

        assert_eq!((closed.generation, closed.revision), (generation, 3));
        assert!(!closed.available && !closed.can_go_back && !closed.is_loading);
        assert_eq!(panes.open_generation(Provider::Chatgpt), None);
        assert_eq!(panes.observe(Provider::Chatgpt, generation, LOADING), None);
        assert!(!panes.end_request(Provider::Chatgpt, "request-1"));
        assert!(panes.begin_request(Provider::Chatgpt, "request-2").is_err());
        assert_eq!(panes.retire(Provider::Chatgpt), None);
        assert_eq!(panes.state(Provider::Chatgpt), closed);
    }

    #[test]
    fn a_pane_that_never_existed_is_unavailable() {
        let panes = ProviderPanes::default();

        let state = panes.state(Provider::Gemini);

        assert_eq!((state.generation, state.revision), (0, 0));
        assert!(!state.available);
        assert_eq!(panes.retire(Provider::Gemini), None);
        assert!(panes.begin_request(Provider::Gemini, "request-1").is_err());
    }

    #[test]
    fn a_prompt_waits_while_the_page_loads() {
        let panes = ProviderPanes::default();
        let generation = panes.open(Provider::Chatgpt).generation;

        let refused = panes
            .begin_request(Provider::Chatgpt, "request-1")
            .unwrap_err();
        assert_eq!(refused.code, ProviderErrorCode::NavigationBlocked);
        assert!(!panes.end_request(Provider::Chatgpt, "request-1"));

        panes.observe(Provider::Chatgpt, generation, LOADED);
        panes.begin_request(Provider::Chatgpt, "request-1").unwrap();
    }

    #[test]
    fn a_late_report_from_a_replaced_pane_changes_nothing_for_a_prompt() {
        let panes = ProviderPanes::default();
        let replaced = panes.open(Provider::Chatgpt).generation;
        let current = panes.open(Provider::Chatgpt).generation;

        panes.observe(Provider::Chatgpt, replaced, LOADED);
        assert!(panes.begin_request(Provider::Chatgpt, "request-1").is_err());

        panes.observe(Provider::Chatgpt, current, LOADED);
        panes.observe(Provider::Chatgpt, replaced, LOADING);
        panes.begin_request(Provider::Chatgpt, "request-1").unwrap();
    }

    #[test]
    fn only_the_newest_placement_can_be_answered_and_only_once() {
        let (panes, _) = loaded_pane();
        panes.begin_request(Provider::Chatgpt, "request-1").unwrap();
        panes.begin_request(Provider::Chatgpt, "request-2").unwrap();

        assert!(!panes.end_request(Provider::Chatgpt, "request-1"));
        assert!(!panes.end_request(Provider::Gemini, "request-2"));
        assert!(panes.end_request(Provider::Chatgpt, "request-2"));
        assert!(!panes.end_request(Provider::Chatgpt, "request-2"));
    }

    #[test]
    fn replacing_the_page_or_the_pane_drops_the_placement() {
        let (panes, _) = loaded_pane();
        panes.begin_request(Provider::Chatgpt, "request-1").unwrap();
        panes.abandon_request(Provider::Chatgpt);
        assert!(!panes.end_request(Provider::Chatgpt, "request-1"));

        panes.begin_request(Provider::Chatgpt, "request-2").unwrap();
        panes.open(Provider::Chatgpt);
        assert!(!panes.end_request(Provider::Chatgpt, "request-2"));
    }

    #[test]
    fn a_crashed_thread_does_not_disable_the_panes() {
        let (panes, generation) = loaded_pane();

        let crashed = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _registry = panes.registry();
                    panic!("this thread crashes on purpose");
                })
                .join()
        });

        assert!(crashed.is_err());
        assert_eq!(panes.open_generation(Provider::Chatgpt), Some(generation));
        panes.begin_request(Provider::Chatgpt, "request-1").unwrap();
        assert!(panes.end_request(Provider::Chatgpt, "request-1"));
    }
}
