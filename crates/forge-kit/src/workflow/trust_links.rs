use super::covers_resolved as covers;

#[cfg(unix)]
#[test]
fn trust_follows_filesystem_links_before_comparing_paths() {
    let root = std::env::temp_dir().join(format!("ff-trust-links-{}", std::process::id()));
    let trusted = root.join("trusted");
    let outside = root.join("outside");
    let backslash_sibling = root.join("trusted\\evil");
    std::fs::create_dir_all(trusted.join("child")).unwrap();
    std::fs::create_dir_all(outside.join("deep")).unwrap();
    std::fs::create_dir_all(&backslash_sibling).unwrap();
    std::os::unix::fs::symlink(&outside, trusted.join("escape")).unwrap();
    std::os::unix::fs::symlink(trusted.join("child"), trusted.join("inside")).unwrap();
    std::os::unix::fs::symlink(&trusted, root.join("alias")).unwrap();
    std::os::unix::fs::symlink("missing", trusted.join("dangling")).unwrap();
    std::os::unix::fs::symlink(&backslash_sibling, trusted.join("backslash-escape")).unwrap();
    let allowed = vec![trusted.to_string_lossy().into_owned()];
    assert!(covers(&allowed, &trusted.join("inside"), false));
    assert!(covers(&allowed, &trusted.join("child/new"), false));
    assert!(!covers(&allowed, &trusted.join("escape/deep"), false));
    assert!(!covers(&allowed, &trusted.join("escape/new"), false));
    assert!(!covers(&allowed, &trusted.join("escape/deep/.."), false));
    assert!(!covers(&allowed, &trusted.join("dangling/new"), false));
    assert!(!covers(&allowed, &trusted.join("backslash-escape"), false));
    assert!(covers(&allowed, &root.join("alias/child"), false));
    assert!(covers(
        &[root.join("alias").to_string_lossy().into_owned()],
        &trusted,
        false
    ));
    std::fs::remove_dir_all(root).unwrap();
}
