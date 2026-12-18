use super::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Fixture(Runtime);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "forge-haskell-cache-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let runtime = Runtime {
            root,
            packages: vec![],
            skia: false,
            tui: false,
        };
        fs::create_dir_all(runtime.haskell_dir().join("Ccl")).unwrap();
        fs::write(runtime.haskell_dir().join("Ccl.hs"), "module Ccl where\n").unwrap();
        fs::write(
            runtime.haskell_dir().join("Ccl/Button.hs"),
            "module Ccl.Button where\n",
        )
        .unwrap();
        fs::write(runtime.haskell_dir().join("modules.txt"), "Ccl.Button\n").unwrap();
        Self(runtime)
    }
    fn install(&self, bytes: &[u8]) {
        let paths = if cfg!(windows) {
            vec![self.0.dll_file(), self.0.dll_implib_file()]
        } else {
            vec![self.0.lib_file()]
        };
        for path in paths {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0.root).unwrap();
    }
}

#[test]
fn package_payload_and_native_abi_are_immutable_across_updates() {
    let fixture = Fixture::new();
    fixture.install(b"native ABI one");
    let first = publish(&fixture.0).unwrap().unwrap();
    let tarball = first.path.join(format!("ccl-ffi-{}.tar.gz", first.version));
    let modified = fs::metadata(&tarball).unwrap().modified().unwrap();
    let mut archive =
        tar::Archive::new(flate2::read::GzDecoder::new(File::open(&tarball).unwrap()));
    let payload: BTreeMap<_, _> = archive
        .entries()
        .unwrap()
        .map(|entry| {
            let mut entry = entry.unwrap();
            let path = entry.path().unwrap().into_owned();
            let mut text = String::new();
            entry.read_to_string(&mut text).unwrap();
            (path, text)
        })
        .collect();
    let root = PathBuf::from(format!("ccl-ffi-{}", first.version));
    assert_eq!(
        payload[&root.join("Ccl/Button.hs")],
        "module Ccl.Button where\n"
    );
    let cabal = &payload[&root.join("ccl-ffi.cabal")];
    assert!(cabal.contains(&format!("version: {}\n", first.version)));
    assert!(cabal.contains(&quoted_path(&first.path.parent().unwrap().join("lib"))));
    let same = publish(&fixture.0).unwrap().unwrap();
    assert_eq!(same.version, first.version);
    assert_eq!(
        fs::metadata(&tarball).unwrap().modified().unwrap(),
        modified
    );
    fixture.install(b"native ABI two");
    let second = publish(&fixture.0).unwrap().unwrap();
    assert_ne!(first.version, second.version);
    let name = if cfg!(windows) {
        super::super::capi::DLL_NAME
    } else {
        super::super::capi::lib_name()
    };
    assert_eq!(
        fs::read(first.path.parent().unwrap().join("lib").join(name)).unwrap(),
        b"native ABI one"
    );
    fs::write(
        fixture.0.haskell_dir().join("Ccl/Button.hs"),
        "module Ccl.Button where\nchanged = True\n",
    )
    .unwrap();
    let third = publish(&fixture.0).unwrap().unwrap();
    assert_ne!(second.version, third.version);
}

#[test]
fn two_projects_share_dependency_and_preserve_settings_after_bootstrap() {
    let fixture = Fixture::new();
    let first = fixture.0.root.join("project one λ");
    let second = fixture.0.root.join("project-two");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    let settings = "packages: ./*.cabal\noptimization: 2\npackage my-app\n  ghc-options: -Wall\n";
    fs::write(first.join("cabal.project"), settings).unwrap();
    write_project(&first, &fixture.0).unwrap();
    assert!(
        fs::read_to_string(first.join("cabal.project"))
            .unwrap()
            .contains(&quoted_path(&fixture.0.haskell_dir()))
    );
    assert!(super::super::haskell_forms::is_ccl_project(&first));
    fixture.install(b"native ABI");
    refresh_project(&first, &fixture.0).unwrap();
    refresh_project(&second, &fixture.0).unwrap();
    assert!(super::super::haskell_forms::is_ccl_project(&first));
    let one = fs::read_to_string(first.join("cabal.project")).unwrap();
    let two = fs::read_to_string(second.join("cabal.project")).unwrap();
    assert!(one.starts_with(settings));
    // The 89+ generated modules of ccl-ffi compile in parallel (38 s to 16 s on the Windows host).
    assert!(
        one.contains("package ccl-ffi\n  ghc-options: -j\n"),
        "{one}"
    );
    let repository = publish(&fixture.0).unwrap().unwrap();
    // The same block apart from where each project is (an absolute `url:` names its own folder).
    let key = repository
        .path
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let rel = format!(".forge/ccl-repo/{key}");
    let block = |text: &str, dir: &Path| {
        text.split_once(BEGIN)
            .unwrap()
            .1
            .replace(&repository_url(dir, &rel), "URL")
    };
    assert_eq!(block(&one, &first), block(&two, &second));
    assert!(block(&one, &first).contains("url: URL\n"), "{one}");
    let archive = format!("ccl-ffi-{}.tar.gz", repository.version);
    let relative = PathBuf::from(".forge/ccl-repo")
        .join(repository.path.parent().unwrap().file_name().unwrap())
        .join(&archive);
    assert_eq!(
        fs::read(first.join(&relative)).unwrap(),
        fs::read(second.join(&relative)).unwrap()
    );
    assert_eq!(
        fs::read(first.join(&relative)).unwrap(),
        fs::read(repository.path.join(&archive)).unwrap()
    );
    assert!(!one.contains(&quoted_path(&fixture.0.haskell_dir())));
    assert!(!write_project(&first, &fixture.0).unwrap());
    assert_eq!(
        refresh_project(&first, &fixture.0).unwrap(),
        repository.path.parent().unwrap().join("lib")
    );
    assert!(!first.join("dist-newstyle").exists());
}

#[test]
fn simultaneous_publishers_observe_one_complete_repository() {
    let fixture = Fixture::new();
    fixture.install(b"native ABI");
    std::thread::scope(|scope| {
        let first = scope.spawn(|| publish(&fixture.0).unwrap().unwrap());
        let second = scope.spawn(|| publish(&fixture.0).unwrap().unwrap());
        let first = first.join().unwrap();
        let second = second.join().unwrap();
        assert_eq!(first.path, second.path);
        assert!(
            first
                .path
                .join(format!("ccl-ffi-{}.tar.gz", first.version))
                .is_file()
        );
    });
}

#[test]
fn legacy_projects_remain_detectable_after_migration() {
    let fixture = Fixture::new();
    let project = fixture.0.root.join("legacy");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("cabal.project"), "-- Made by Final Forge before each build: where the CCL runtime is.\npackages:\n  ./*.cabal\n  /old/runtime/haskell\noptimization: 2\n").unwrap();
    assert!(super::super::haskell_forms::is_ccl_project(&project));
    write_project(&project, &fixture.0).unwrap();
    assert!(super::super::haskell_forms::is_ccl_project(&project));
    fixture.install(b"native ABI");
    refresh_project(&project, &fixture.0).unwrap();
    assert!(super::super::haskell_forms::is_ccl_project(&project));
    assert!(
        fs::read_to_string(project.join("cabal.project"))
            .unwrap()
            .contains("optimization: 2")
    );
}

#[test]
fn crlf_refresh_replaces_the_constraint_without_duplicating_the_block() {
    let fixture = Fixture::new();
    fixture.install(b"first ABI");
    let project = fixture.0.root.join("crlf");
    fs::create_dir_all(&project).unwrap();
    refresh_project(&project, &fixture.0).unwrap();
    let path = project.join("cabal.project");
    let original = fs::read_to_string(&path).unwrap().replace('\n', "\r\n");
    fs::write(&path, &original).unwrap();
    assert!(super::super::haskell_forms::is_ccl_project(&project));
    assert!(!write_project(&project, &fixture.0).unwrap());
    fixture.install(b"second ABI");
    refresh_project(&project, &fixture.0).unwrap();
    let updated = fs::read_to_string(path).unwrap();
    assert_eq!(updated.matches(BEGIN).count(), 1);
    assert_eq!(updated.matches("constraints: ccl-ffi ==").count(), 1);
    assert!(updated.starts_with("packages: ./*.cabal\r\n"));
    assert_ne!(original, updated);
}

#[test]
fn the_repository_url_is_absolute_when_the_path_is_plain() {
    let rel = ".forge/ccl-repo/abc";
    #[cfg(windows)]
    {
        let url = repository_url(Path::new(r"C:\Users\A12345~1\Temp\project1"), rel);
        assert_eq!(
            url,
            "file+noindex:C:/Users/A12345~1/Temp/project1/.forge/ccl-repo/abc"
        );
        assert_eq!(
            repository_url(Path::new(r"C:\My Projects\p"), rel),
            format!("file+noindex:./{rel}")
        );
    }
    #[cfg(not(windows))]
    {
        assert_eq!(
            repository_url(Path::new("/home/a/p"), rel),
            "file+noindex:///home/a/p/.forge/ccl-repo/abc"
        );
        assert_eq!(
            repository_url(Path::new("/home/a/My Projects/p"), rel),
            format!("file+noindex:./{rel}")
        );
        assert_eq!(
            repository_url(Path::new("/home/a/projé"), rel),
            format!("file+noindex:./{rel}"),
            "not ASCII"
        );
        assert_eq!(
            repository_url(Path::new("/home/a/100%"), rel),
            format!("file+noindex:./{rel}")
        );
    }
    assert_eq!(
        repository_url(Path::new("relative/p"), rel),
        format!("file+noindex:./{rel}"),
        "a relative project stays relative"
    );
}
