//! A `git.exe` for Wine: the host's git (see unix.rs).  Copy it as git.exe and curl.exe: the name picks the program.
#[path = "../unix.rs"]
mod unix;

use std::io::Read;
use std::time::Duration;

fn main() {
    let exe = std::env::current_exe().unwrap();
    let stem = exe.file_stem().unwrap().to_string_lossy().to_string();
    let prog = if stem == "python" { "python3".to_string() } else { stem };
    let args: Vec<String> = std::env::args().skip(1).map(|a| unix::unix_arg(&a)).collect();
    // curl gets its configuration (the headers, with the key) on standard input.
    let stdin = if prog == "curl" {
        let mut v = Vec::new();
        let _ = std::io::stdin().read_to_end(&mut v);
        // The request body is a file named by a Windows path (`data-binary = "@C:/users/.../body.json"`).
        let drive_c = format!("@{}/drive_c/", std::env::var("WINEPREFIX").unwrap_or_default());
        let text = String::from_utf8_lossy(&v).replace("@C:/", &drive_c).replace("@c:/", &drive_c).replace("@Z:/", "@/").replace("@z:/", "@/");
        Some(text.into_bytes())
    } else {
        None
    };
    std::process::exit(unix::run(&prog, &args, stdin, Duration::from_secs(1500), false, args.iter().any(|a| a == "rev-parse")));
}
