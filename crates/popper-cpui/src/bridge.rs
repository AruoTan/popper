use parking_lot::Mutex;
use popper_core::{
    action_sink::ActionEventSink,
    dictionary::DictionarySnapshot,
    models::{ActionStreamEvent, ConnectionTestResult},
    selection::{SelectionEvent, SelectionMonitor},
};
use std::sync::{Arc, mpsc::Sender};

pub enum UiEvent {
    CaptureCandidates {
        session_id: String,
        query: crate::capture::hover::HoverQuery,
        target_index: Option<usize>,
        candidates: Vec<popper_core::capture::CaptureCandidate>,
        pending: bool,
    },
    OpenPin(String),
    OpenQuickAsk,
    OutputError(String),
    ActionStream {
        window_label: String,
        event: ActionStreamEvent,
    },
    Dictionary {
        window_label: String,
        snapshot: DictionarySnapshot,
    },
    Selection(SelectionEvent),
    SelectionMonitorError(Option<String>),
    AccessibilityChanged(bool),
    DraftProviderProbed {
        sync: bool,
        started: std::time::Instant,
        result: ConnectionTestResult,
    },
    EudicBooksLoaded {
        session_id: String,
        result: Result<Vec<popper_core::eudic::StudyBook>, String>,
    },
    EudicAdded {
        session_id: String,
        result: Result<(), String>,
    },
    TranslationSuggestions {
        session_id: String,
        request_id: String,
        version: u64,
        result: Result<Vec<popper_core::dictionary::Suggestion>, String>,
    },
    AudioReady {
        session_id: String,
        url: String,
        result: Result<Vec<u8>, String>,
    },
}
#[derive(Clone)]
pub struct CpuiActionSink {
    handle: tokio::runtime::Handle,
    tx: Sender<UiEvent>,
    waker: Arc<Mutex<Option<cpui::Waker>>>,
}
impl CpuiActionSink {
    pub fn new(handle: tokio::runtime::Handle, tx: Sender<UiEvent>) -> Self {
        Self {
            handle,
            tx,
            waker: Default::default(),
        }
    }
    pub fn set_waker(&self, waker: cpui::Waker) {
        self.waker.lock().get_or_insert(waker);
    }
    pub fn send(&self, event: UiEvent) -> bool {
        if self.tx.send(event).is_err() {
            return false;
        }
        let wake = self.waker.lock().clone();
        if let Some(w) = wake {
            w.wake()
        }
        true
    }
}
impl ActionEventSink for CpuiActionSink {
    fn emit_action_stream(&self, label: &str, event: ActionStreamEvent) -> bool {
        self.send(UiEvent::ActionStream {
            window_label: label.into(),
            event,
        })
    }
    fn emit_dictionary(&self, label: &str, snapshot: DictionarySnapshot) {
        self.send(UiEvent::Dictionary {
            window_label: label.into(),
            snapshot,
        });
    }
    fn spawn<F: Future<Output = ()> + Send + 'static>(&self, future: F) {
        self.handle.spawn(future);
    }
}
pub fn spawn_selection_loop(
    monitor: &mut SelectionMonitor,
    sink: CpuiActionSink,
) -> Result<(), String> {
    let rx = monitor.take_event_receiver().ok_or("划词监听已绑定")?;
    std::thread::Builder::new()
        .name("selection".into())
        .spawn(move || {
            for event in rx {
                if !sink.send(UiEvent::Selection(event)) {
                    return;
                }
            }
            sink.send(UiEvent::SelectionMonitorError(Some(
                "划词监听已断开".into(),
            )));
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}
