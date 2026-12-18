use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};

fn fixture(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("sync-guard-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn remote_nanosecond_timestamps_match_transfer_guards_exactly() {
    for (text, millis, canonical) in [
        (
            "1700000000.000999999",
            1_700_000_000_000,
            "1:1700000000:000",
        ),
        (
            "1700000000.999999999",
            1_700_000_000_999,
            "1:1700000000:999",
        ),
        ("-0.001999999", -1, "1:-0:001"),
        ("-1.001999999", -1001, "1:-1:001"),
    ] {
        let listing = parse_remote(&format!("1\t{text}\ta\0@done\t0\n"), false).unwrap();
        assert_eq!(listing.files["a"].mtime, millis);
        assert_eq!(version_text(listing.files.get("a")), canonical);
        let receipt = format!("C\0./a\0{canonical}\0");
        assert_eq!(
            transfer_result(receipt.as_bytes(), &["a".into()])
                .unwrap()
                .copied,
            listing.files
        );
    }
}

#[test]
fn sync_preserves_destination_saves_during_transfer() {
    const TEST: &str =
        "remote::sync::transfer_guard_tests::sync_preserves_destination_saves_during_transfer";
    if let Some(dir) = std::env::var_os("FF_SYNC_RACE_ROOT") {
        let dir = std::path::PathBuf::from(dir);
        let mode = std::env::var("FF_SYNC_RACE_MODE").unwrap();
        let remote = dir.join("remote");
        let mirror = dir.join("mirror");
        let mut base = Base::load(&mirror).unwrap();
        let original = base.files["a"];
        let report = sync_once(
            &Transport::Local,
            remote.to_str().unwrap(),
            &mirror,
            &mut base,
        )
        .unwrap();
        let target = if mode == "pull" || mode == "delete_local" {
            &mirror
        } else {
            &remote
        };
        assert_eq!(
            std::fs::read_to_string(target.join("a")).unwrap(),
            "saved during transfer",
            "{mode}"
        );
        assert_eq!(report.conflicts, ["a"], "{mode}");
        assert_eq!(base.files["a"], original, "a conflict must retain its base");
        return;
    }
    let mut failures = Vec::new();
    for mode in ["pull", "push", "delete_local", "delete_remote"] {
        let dir = fixture(&format!("destination-race-{mode}"));
        let remote = dir.join("remote");
        let mirror = dir.join("mirror");
        std::fs::create_dir_all(&remote).unwrap();
        std::fs::write(remote.join("a"), "original").unwrap();
        sync_once(
            &Transport::Local,
            remote.to_str().unwrap(),
            &mirror,
            &mut Base::default(),
        )
        .unwrap();
        match mode {
            "pull" => std::fs::write(remote.join("a"), "remote changed").unwrap(),
            "push" => std::fs::write(mirror.join("a"), "local changed").unwrap(),
            "delete_local" => std::fs::remove_file(remote.join("a")).unwrap(),
            "delete_remote" => std::fs::remove_file(mirror.join("a")).unwrap(),
            _ => unreachable!(),
        }
        if mode.starts_with("delete_") {
            std::fs::write(mirror.join("trigger"), "trigger a transfer before deletion").unwrap();
        }
        let target = if mode == "pull" || mode == "delete_local" {
            &mirror
        } else {
            &remote
        };
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let tar = bin.join("tar");
        let actual_tar = crate::lang::find_on_path("tar").unwrap();
        std::fs::write(&tar, format!(
            "#!/bin/sh\nif [ \"$1\" = -cf ] && [ ! -e {marker} ]; then\n printf '%s' 'saved during transfer' > {target}\n : > {marker}\nfi\nexec {tar} \"$@\"\n",
            marker = sh_quote(dir.join("saved").to_str().unwrap()),
            target = sh_quote(target.join("a").to_str().unwrap()),
            tar = sh_quote(actual_tar.to_str().unwrap()),
        )).unwrap();
        std::fs::set_permissions(&tar, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        )))
        .unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([TEST, "--exact", "--nocapture"])
            .env("FF_SYNC_RACE_ROOT", &dir)
            .env("FF_SYNC_RACE_MODE", mode)
            .env("PATH", path)
            .output()
            .unwrap();
        if !output.status.success() {
            failures.push(format!(
                "{mode}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn unreadable_local_folder_preserves_remote_files_and_base() {
    let dir = fixture("unreadable");
    let (remote, mirror) = (dir.join("remote"), dir.join("mirror"));
    std::fs::create_dir_all(remote.join("sub")).unwrap();
    std::fs::write(remote.join("sub/a"), "valuable work").unwrap();
    let mut base = Base::default();
    sync_once(
        &Transport::Local,
        remote.to_str().unwrap(),
        &mirror,
        &mut base,
    )
    .unwrap();
    let original = base.clone();
    std::fs::set_permissions(mirror.join("sub"), std::fs::Permissions::from_mode(0o000)).unwrap();
    assert!(
        std::fs::read_dir(mirror.join("sub")).is_err(),
        "run as an unprivileged user"
    );
    let listing = local_manifest(&mirror);
    let result = sync_once(
        &Transport::Local,
        remote.to_str().unwrap(),
        &mirror,
        &mut base,
    );
    std::fs::set_permissions(mirror.join("sub"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!listing.complete);
    assert_eq!(
        std::fs::read_to_string(remote.join("sub/a")).unwrap(),
        "valuable work"
    );
    assert_eq!(base, original);
    assert!(!result.unwrap().warnings.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn initial_agreement_requires_equal_bytes() {
    for (label, remote_bytes, expected_conflicts) in
        [("different", "BBBB", vec!["a"]), ("equal", "AAAA", vec![])]
    {
        let dir = fixture(label);
        let (remote, mirror) = (dir.join("remote"), dir.join("mirror"));
        for (root, bytes) in [(&remote, remote_bytes), (&mirror, "AAAA")] {
            std::fs::create_dir_all(root).unwrap();
            std::fs::write(root.join("a"), bytes).unwrap();
            std::fs::File::options()
                .write(true)
                .open(root.join("a"))
                .unwrap()
                .set_times(
                    std::fs::FileTimes::new()
                        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1000)),
                )
                .unwrap();
        }
        let mut base = Base::default();
        let report = sync_once(
            &Transport::Local,
            remote.to_str().unwrap(),
            &mirror,
            &mut base,
        )
        .unwrap();
        assert_eq!(report.conflicts, expected_conflicts);
        assert_eq!(base.files.contains_key("a"), remote_bytes == "AAAA");
        assert_eq!(std::fs::read_to_string(mirror.join("a")).unwrap(), "AAAA");
        assert_eq!(
            std::fs::read_to_string(remote.join("a")).unwrap(),
            remote_bytes
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn transfers_and_deletes_reject_symlink_destinations() {
    let mut failures = Vec::new();
    for operation in ["pull", "push", "delete"] {
        for link in ["parent", "leaf", "stage"] {
            if operation == "delete" && link == "stage" {
                continue;
            }
            let dir = fixture(&format!("{operation}-{link}"));
            let (remote, mirror, outside) =
                (dir.join("remote"), dir.join("mirror"), dir.join("outside"));
            for root in [&remote, &mirror, &outside] {
                std::fs::create_dir_all(root.join("sub")).unwrap();
            }
            std::fs::write(outside.join("a"), "outside work").unwrap();
            std::fs::create_dir_all(outside.join("incoming")).unwrap();
            std::fs::write(outside.join("incoming/sentinel"), "keep staging neighbor").unwrap();
            let (source, dest) = if operation == "pull" {
                (&remote, &mirror)
            } else {
                (&mirror, &remote)
            };
            std::fs::write(source.join("sub/a"), "new content").unwrap();
            match link {
                "parent" => {
                    std::fs::remove_dir(dest.join("sub")).unwrap();
                    symlink(&outside, dest.join("sub")).unwrap();
                }
                "leaf" => symlink(outside.join("a"), dest.join("sub/a")).unwrap(),
                "stage" => symlink(&outside, dest.join(".rust-studio-sync")).unwrap(),
                _ => unreachable!(),
            }
            let files = vec!["sub/a".to_string()];
            let result = match operation {
                "pull" => pull(
                    &Transport::Local,
                    remote.to_str().unwrap(),
                    &mirror,
                    &files,
                    &NEVER,
                ),
                "push" => push(
                    &Transport::Local,
                    remote.to_str().unwrap(),
                    &mirror,
                    &files,
                    &NEVER,
                ),
                "delete" => {
                    delete_remote(&Transport::Local, remote.to_str().unwrap(), &files, &NEVER)
                }
                _ => unreachable!(),
            };
            if result.is_ok()
                || std::fs::read_to_string(outside.join("a")).ok().as_deref()
                    != Some("outside work")
                || std::fs::read_to_string(outside.join("incoming/sentinel"))
                    .ok()
                    .as_deref()
                    != Some("keep staging neighbor")
            {
                failures.push(format!("{operation}/{link}: {result:?}"));
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
