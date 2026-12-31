use crate::win::clipboard::ClipboardItem;
use crate::win::hotkeys::HotkeyPayload;
use crate::win::systray::TrayItem;

pub type EventSender = async_channel::Sender<CoreEvent>;
pub type EventReceiver = async_channel::Receiver<CoreEvent>;

#[derive(Debug, Clone)]
pub enum CoreEvent {
    Hotkey(HotkeyPayload),
    ClipboardUpdated(Vec<ClipboardItem>),
    TrayUpdated(Vec<TrayItem>),
}

pub fn create_event_bus() -> (EventSender, EventReceiver) {
    async_channel::unbounded()
}
