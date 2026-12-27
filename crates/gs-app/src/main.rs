#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
extern "system" {
    fn AttachConsole(dwProcessId: u32) -> i32;
}

fn main() {
    // Pure GUI subsystem on Windows: never spawn a black console window behind the app.
    // Only when explicitly invoked with CLI smoke flags do we attach to the caller's terminal.
    if cfg!(target_os = "windows") && std::env::args().any(|a| a.starts_with("--smoke")) {
        #[cfg(target_os = "windows")]
        unsafe {
            AttachConsole(u32::MAX); // ATTACH_PARENT_PROCESS
        }
    }
    github_store::run_desktop();
}
