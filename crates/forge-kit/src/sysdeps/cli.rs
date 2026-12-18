//! `final-forge --sysdeps [options] [dependency keys...]`: what the Install missing tools dialog would
//! do, on the command line (for scripts and the container tests).
//!
//!   --sysdeps                 the system, then every dependency with its status
//!   --sysdeps cmake gdb       the plan to install those that are missing
//!   --sysdeps --all cmake     plan for them even when they are installed
//!   --sysdeps --size cmake    also run the dry run and print the sizes
//!   --sysdeps --run cmake     run the administrator command (as root or with pkexec/sudo), like the dialog's button

use super::{Context, Dep, deps, detect, plan};

/// Runs the command; returns the exit code.
pub fn run(args: &[String]) -> i32 {
    let flag = |f: &str| args.iter().any(|a| a == f);
    let keys: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let ctx = Context::detect();
    println!("system: {}", ctx.summary());
    if let Some(m) = ctx.distro.immutable_message() {
        println!("note: {}", m.replace('\n', " "));
    }
    if keys.is_empty() {
        let rows: Vec<(Dep, bool)> = deps::ALL
            .iter()
            .map(|d| (*d, detect::present(*d, &detect::SystemProbe)))
            .collect();
        for (d, ok) in &rows {
            println!(
                "{} {}",
                if *ok { "present" } else { "missing" },
                deps::info_of(*d).key
            );
        }
        return 0;
    }
    let mut wanted = Vec::new();
    for k in keys {
        match deps::by_key(k) {
            Some(d) => wanted.push(d),
            None => {
                eprintln!("unknown dependency {k}");
                return 2;
            }
        }
    }
    let missing = if flag("--all") {
        wanted.clone()
    } else {
        detect::missing(&wanted, &detect::SystemProbe)
    };
    println!(
        "missing: {}",
        missing
            .iter()
            .map(|d| deps::info_of(*d).key)
            .collect::<Vec<_>>()
            .join(" ")
    );
    if missing.is_empty() {
        return 0;
    }
    let refresh = ctx.distro.usable_manager() == Some(super::PackageManager::Apt)
        && plan::apt_lists_stale(
            std::path::Path::new("/var/lib/apt/lists"),
            std::time::SystemTime::now(),
        );
    let p = ctx.plan(&missing, &|pm, n| plan::package_exists(pm, n), refresh);
    if let Some(b) = &p.blocked {
        println!("blocked: {}", b.replace('\n', " "));
    }
    for (d, t) in &p.resolved.manual {
        println!("manual: {}: {t}", deps::info_of(*d).key);
    }
    for d in &p.resolved.unavailable {
        println!("unavailable: {}", deps::info_of(*d).key);
    }
    let Some(c) = &p.system else { return 0 };
    println!("command: {}", c.display);
    if flag("--size")
        && let Some(pm) = p.manager
    {
        let argv = plan::dry_run_command(pm, &p.resolved.packages);
        match std::process::Command::new(&argv[0])
            .args(&argv[1..])
            .output()
        {
            Ok(o) => println!(
                "size: {}",
                plan::parse_dry_run(
                    pm,
                    &(String::from_utf8_lossy(&o.stdout).to_string()
                        + &String::from_utf8_lossy(&o.stderr))
                )
                .summary()
            ),
            Err(e) => println!("size: {e}"),
        }
    }
    if flag("--run") {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let r = super::run::run_streaming(&c.argv, &[], &|l| println!("| {l}"), &cancel);
        let outcome = plan::classify(r.code, &r.output);
        println!("exit: {:?}", r.code);
        println!(
            "outcome: {}",
            match &outcome {
                plan::Outcome::Installed => "installed".to_string(),
                plan::Outcome::Failed(f) => format!("failed: {}", f.message().replace('\n', " ")),
            }
        );
        let still = detect::missing(&missing, &detect::SystemProbe);
        println!(
            "still missing: {}",
            still
                .iter()
                .map(|d| deps::info_of(*d).key)
                .collect::<Vec<_>>()
                .join(" ")
        );
        return if still.is_empty() { 0 } else { 1 };
    }
    0
}
