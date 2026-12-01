//! System services the engine asks Android for.
// shortcut: no-ops until the mobile app wires its Java helpers; wire them with the lock-screen work.

pub fn scan_code() {}

pub fn notify(_title: &str, _body: &str) {}

pub fn install_package(_path: &std::path::Path) -> Result<(), String> {
    Err("Android updates are not wired yet".into())
}
