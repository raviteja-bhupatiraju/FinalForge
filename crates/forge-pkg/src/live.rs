//! Live checks against the real registries (network; `cargo test -p forge-pkg live -- --ignored`).

use super::registry::*;
use super::*;

fn http() -> Http {
    let dir = std::env::temp_dir().join(format!("rs-pkg-live-{}", std::process::id()));
    Http::curl(HttpConfig {
        cache_dir: Some(dir),
        ..Default::default()
    })
}

fn check(r: &dyn Registry, search: &str, exact: &str, min_versions: usize) {
    let h = http();
    let hits = r
        .search(&h, search, 0)
        .unwrap_or_else(|e| panic!("{:?} search: {e}", r.eco()));
    assert!(!hits.is_empty(), "{:?}: no hits for {search}", r.eco());
    assert!(
        hits.iter().any(|x| x.name == exact),
        "{:?}: {exact} not among {:?}",
        r.eco(),
        hits.iter().map(|x| &x.name).collect::<Vec<_>>()
    );
    let v = r
        .versions(&h, exact)
        .unwrap_or_else(|e| panic!("{:?} versions: {e}", r.eco()));
    assert!(
        v.len() >= min_versions,
        "{:?}: {} versions",
        r.eco(),
        v.len()
    );
    let latest = r
        .latest(&h, exact, None, false)
        .unwrap()
        .expect("a latest version");
    let d = r
        .details(&h, exact, Some(&latest.version))
        .unwrap_or_else(|e| panic!("{:?} details: {e}", r.eco()));
    println!(
        "{:?}: {} hits, {} versions, latest {}, details: {:?}",
        r.eco(),
        hits.len(),
        v.len(),
        latest.version,
        d.markdown().lines().next()
    );
}

#[test]
#[ignore = "needs the internet"]
fn live_crates() {
    check(&Crates, "serde", "serde", 100);
    let d = Crates.details(&http(), "serde", None).unwrap();
    assert!(d.features.iter().any(|f| f == "derive"));
}

#[test]
#[ignore = "needs the internet"]
fn live_npm() {
    check(&Npm, "react", "react", 100);
    check_scoped();
}

fn check_scoped() {
    let v = Npm.versions(&http(), "@types/node").unwrap();
    assert!(v.len() > 100);
}

#[test]
#[ignore = "needs the internet"]
fn live_pypi() {
    check(&PyPI, "requests", "requests", 50);
    // Not in the top list or not: exact lookup works either way.
    let hits = PyPI.search(&http(), "Typing_Extensions", 0).unwrap();
    assert!(
        hits.iter()
            .any(|h| h.name.to_lowercase().replace('_', "-") == "typing-extensions")
    );
    let d = PyPI.details(&http(), "requests", None).unwrap();
    assert!(d.features.iter().any(|f| f == "socks"), "{:?}", d.features);
}

#[test]
#[ignore = "needs the internet"]
fn live_go() {
    let h = http();
    let hits = GoProxy.search(&h, "github.com/gorilla/mux", 0).unwrap();
    assert_eq!(hits[0].name, "github.com/gorilla/mux");
    let v = GoProxy.versions(&h, "github.com/gorilla/mux").unwrap();
    assert!(v.iter().any(|x| x.version == "v1.8.1"));
    let d = GoProxy
        .details(&h, "github.com/gorilla/mux", Some("v1.8.1"))
        .unwrap();
    assert!(d.documentation.unwrap().contains("pkg.go.dev"));
}

#[test]
#[ignore = "needs the internet"]
fn live_vcpkg() {
    check(&Vcpkg, "zlib", "zlib", 5);
    assert!(
        Vcpkg
            .details(&http(), "fmt", None)
            .unwrap()
            .description
            .len()
            > 3
    );
}

#[test]
#[ignore = "needs the internet"]
fn live_conan() {
    check(&Conan, "zlib", "zlib", 3);
}

#[test]
#[ignore = "needs the internet"]
fn live_osv() {
    let r = osv_query(
        &http(),
        Eco::Npm,
        &[
            ("lodash".into(), "4.17.15".into()),
            ("react".into(), "19.0.0".into()),
        ],
    )
    .unwrap();
    assert!(!r[0].is_empty(), "lodash 4.17.15 has advisories");
    let r = osv_query(&http(), Eco::Crates, &[("time".into(), "0.1.43".into())]).unwrap();
    assert!(!r[0].is_empty());
}
