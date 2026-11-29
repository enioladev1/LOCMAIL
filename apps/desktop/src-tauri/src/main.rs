//! LOC MAIL desktop application.

// Do not open a console window next to the application on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    locmail_desktop_lib::run()
}
