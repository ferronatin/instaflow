//! Ordered async listeners. Clones share the same registrations.
use super::*;
use std::{
    pin::Pin,
    sync::{Arc, Mutex},
};
type Callback = Arc<
    dyn Fn(Instagram, Arc<Event>) -> Pin<Box<dyn Future<Output = Result<()>> + Send>> + Send + Sync,
>;
#[derive(Clone)]
struct Entry {
    id: u64,
    kind: Kind,
    priority: i32,
    once: bool,
    callback: Callback,
}
#[derive(Default)]
struct Registry {
    next: u64,
    list: Vec<Entry>,
}
#[derive(Clone, Default)]
pub struct Dispatcher(Arc<Mutex<Registry>>);
impl Dispatcher {
    /// Higher priorities run first. Single-use handlers are claimed before any callback runs.
    pub fn on<F, T>(&self, kind: Kind, priority: i32, once: bool, f: F) -> u64
    where
        F: Fn(Instagram, Arc<Event>) -> T + Send + Sync + 'static,
        T: Future<Output = Result<()>> + Send + 'static,
    {
        let mut r = self.0.lock().unwrap_or_else(|p| p.into_inner());
        r.next += 1;
        let id = r.next;
        r.list.push(Entry {
            id,
            kind,
            priority,
            once,
            callback: Arc::new(move |a, b| Box::pin(f(a, b))),
        });
        r.list.sort_by_key(|e| std::cmp::Reverse(e.priority));
        id
    }
    pub fn remove(&self, id: u64) {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .list
            .retain(|e| e.id != id)
    }
    /// Run matching callbacks sequentially and return the IDs of failed or panicking listeners.
    pub async fn dispatch(&self, client: &Instagram, event: Arc<Event>) -> Vec<u64> {
        let entries = {
            let mut r = self.0.lock().unwrap_or_else(|p| p.into_inner());
            let entries: Vec<_> = r
                .list
                .iter()
                .filter(|e| e.kind == event.kind)
                .cloned()
                .collect();
            r.list.retain(|e| !e.once || e.kind != event.kind);
            entries
        };
        let mut failed = vec![];
        for entry in entries {
            let api = client.clone();
            let ev = event.clone();
            if !matches!(
                tokio::spawn(async move { (entry.callback)(api, ev).await }).await,
                Ok(Ok(()))
            ) {
                failed.push(entry.id)
            }
        }
        failed
    }
}
