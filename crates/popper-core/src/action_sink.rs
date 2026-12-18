use std::future::Future;

use crate::{dictionary::DictionarySnapshot, models::ActionStreamEvent};

pub trait ActionEventSink: Clone + Send + Sync + 'static {
    fn emit_action_stream(&self, window_label: &str, event: ActionStreamEvent) -> bool;
    fn emit_dictionary(&self, window_label: &str, snapshot: DictionarySnapshot);
    fn spawn<F>(&self, future: F)
    where
        F: Future<Output = ()> + Send + 'static;
}
