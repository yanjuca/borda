#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().any(|a| a == "--hotkey-helper") {
        borda_lib::run_hotkey_helper();
        return;
    }
    borda_lib::run()
}
