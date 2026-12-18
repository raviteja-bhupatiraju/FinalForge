//! Python fallback: import sorting (`fallback`).

use super::fallback;
use super::test_support::run;
#[test]
fn python_imports_sort_after_the_docstring() {
    let src = "#!/usr/bin/env python\n\"\"\"Doc.\"\"\"\nimport sys\nfrom os import path\nimport abc\nimport sys\nfrom __future__ import annotations\n\nimport zlib\nimport re\n\nx = 1\n";
    let out = run(src, fallback::organize_python_imports(src).unwrap());
    assert_eq!(
        out,
        "#!/usr/bin/env python\n\"\"\"Doc.\"\"\"\nfrom __future__ import annotations\nimport abc\nimport sys\nfrom os import path\n\nimport re\nimport zlib\n\nx = 1\n"
    );
}

#[test]
fn python_imports_stop_at_what_they_cannot_reorder() {
    let src = "import b\nimport a\nfrom x import (\n    q,\n)\nimport z\nimport y\n";
    let out = run(src, fallback::organize_python_imports(src).unwrap());
    assert_eq!(
        out,
        "import a\nimport b\nfrom x import (\n    q,\n)\nimport z\nimport y\n"
    );
    assert!(
        fallback::organize_python_imports("import a\nimport b\n")
            .unwrap()
            .is_empty()
    );
    // Indented imports (inside try:) are not touched.
    assert!(
        fallback::organize_python_imports(
            "try:\n    import b\n    import a\nexcept ImportError:\n    pass\n"
        )
        .unwrap()
        .is_empty()
    );
}
