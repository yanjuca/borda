use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
};

/// RAII guard for COM initialization (STA or MTA).
/// Safely uninitializes COM on drop ONLY when this guard incremented the init count
/// (i.e. `S_OK` or `S_FALSE`), ignoring `RPC_E_CHANGED_MODE` without uninitializing.
pub struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    pub fn init_sta() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }

    pub fn init_mta() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Runs a WinRT closure on a dedicated MTA thread with a timeout so `IAsyncOperation::get()`
/// NEVER deadlocks an STA UI thread or blocks Tauri IPC indefinitely.
pub fn run_winrt_mta<T, F>(timeout_ms: u64, f: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _com = ComGuard::init_mta();
        let val = f();
        let _ = tx.send(val);
    });
    rx.recv_timeout(std::time::Duration::from_millis(timeout_ms)).ok()
}
