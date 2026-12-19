//! Thread-safe notification that a frontend should refresh its view of Rust state.
use std::sync::Arc;

/// Schedule a repaint and return immediately. A caller can still hold engine
/// locks, so read state on the next frame, never synchronously in this callback.
pub(crate) type UiWake = Arc<dyn Fn() + Send + Sync>;

#[cfg(test)]
mod tests {
    use crate::{
        engine::{Core, UiEvent},
        storage::Settings,
        updater::UpdateManager,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    };

    #[test]
    fn delivery_precedes_wake_and_callback_can_be_replaced() {
        let (core, events) = Core::new(Settings::default(), true);
        core.repaint();
        let events = Mutex::new(events);
        let weak = Arc::downgrade(&core);
        let count = Arc::new(AtomicUsize::new(0));
        let calls = count.clone();
        core.set_ui_wake(Arc::new(move || {
            assert!(matches!(
                events.lock().unwrap().try_recv(),
                Ok(UiEvent::DictionaryUpdated)
            ));
            calls.fetch_add(1, Ordering::Relaxed);
            let next = calls.clone();
            weak.upgrade().unwrap().set_ui_wake(Arc::new(move || {
                next.fetch_add(10, Ordering::Relaxed);
            }));
        }));
        core.emit(UiEvent::DictionaryUpdated);
        core.repaint();
        assert_eq!(count.load(Ordering::Relaxed), 11);
    }

    #[test]
    fn updater_wakes_after_setting_state_and_allows_replacement() {
        let updates = Arc::new(UpdateManager::new());
        updates.set_error("unattached".into());
        let weak = Arc::downgrade(&updates);
        let count = Arc::new(AtomicUsize::new(0));
        let calls = count.clone();
        updates.set_ui_wake(Arc::new(move || {
            let updates = weak.upgrade().unwrap();
            assert!(matches!(updates.snapshot().phase, crate::updater::UpdatePhase::Error(ref msg) if msg == "changed"));
            calls.fetch_add(1, Ordering::Relaxed);
            updates.set_ui_wake(Arc::new(|| {}));
        }));
        updates.set_error("changed".into());
        updates.clear_error();
        assert_eq!(count.load(Ordering::Relaxed), 1);
    }
}
