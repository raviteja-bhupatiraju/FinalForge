//! INI storage escaping and single-string lists.

use ccl::extra::*;
use ccl::prelude::*;

#[test]
fn ini_storage_escapes_values_and_keys() {
    let dir = std::env::temp_dir().join(format!("ccl-ctlreg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("x.ini");
    let _ = std::fs::remove_file(&file);
    let mut s = AppStorage::with_backend(Box::new(IniStorage::open(&file).unwrap()));
    s.write_string("Main/Note", "first\nInjected=evil");
    s.write_string("Main/Pad", "  padded  ");
    s.write_string("Main/Path", "C:\\new\\folder");
    s.write_string("Main/Quoted", "\"q\"");
    s.write_string("Main/a=b", "eq");
    s.write_string("Main/;semi", "comment?");
    s.write_string("Main/Plain", "plain value");
    s.flush().unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("Plain=plain value\n"), "{text}");
    let mut s2 = AppStorage::with_backend(Box::new(IniStorage::open(&file).unwrap()));
    s2.reload().unwrap();
    assert_eq!(s2.read_string("Main/Note", "?"), "first\nInjected=evil");
    assert_eq!(s2.read_string("Main/Injected", "?"), "?");
    assert_eq!(s2.read_string("Main/Pad", "?"), "  padded  ");
    assert_eq!(s2.read_string("Main/Path", "?"), "C:\\new\\folder");
    assert_eq!(s2.read_string("Main/Quoted", "?"), "\"q\"");
    assert_eq!(s2.read_string("Main/a=b", "?"), "eq");
    assert_eq!(s2.read_string("Main/;semi", "?"), "comment?");
    // A file written before escaping still reads.
    std::fs::write(&file, "[Main]\nPath=C:\\old\\dir\nTrail=x \n").unwrap();
    s2.reload().unwrap();
    assert_eq!(s2.read_string("Main/Path", "?"), "C:\\old\\dir");
    assert_eq!(s2.read_string("Main/Trail", "?"), "x ");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn single_string_list_keeps_backslashes() {
    let mut m = AppStorage::default();
    m.options_mut().store_string_list_as_single_string = true;
    let mut l = Strings::new();
    l.add("C:\\new");
    l.add("two");
    m.write_string_list("L", &l);
    let mut back = Strings::new();
    m.read_string_list("L", &mut back, true);
    assert_eq!(
        back.to_vec(),
        vec!["C:\\new".to_string(), "two".to_string()]
    );
}
