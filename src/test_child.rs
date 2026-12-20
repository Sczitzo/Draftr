//! A real, network-independent subprocess for Windows lifecycle tests.
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const CHILD_MARKER: &str = "DRAFTR_TEST_SLEEP_CHILD";

#[test]
fn sleeping_fixture() {
    if std::env::var_os(CHILD_MARKER).as_deref() == Some(std::ffi::OsStr::new("1")) {
        std::thread::sleep(Duration::from_secs(30));
    }
}

pub(crate) fn spawn_sleeping_child() -> (Child, Option<crate::local_llm::JobGuard>) {
    let child = Command::new(std::env::current_exe().expect("test executable path"))
        .args(["--exact", "test_child::sleeping_fixture", "--test-threads=1"])
        .env(CHILD_MARKER, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(0x0800_0000)
        .spawn()
        .expect("spawn network-free sleeping test child");
    let job = crate::local_llm::JobGuard::create();
    if let Some(ref guard) = job {
        let _ = guard.assign(&child);
    }
    (child, job)
}
