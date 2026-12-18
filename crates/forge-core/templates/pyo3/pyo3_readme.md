# $NAME

A Python module written in Rust with PyO3: `src/lib.rs` is the module
`$ID`, `tests/test_module.py` its pytest tests and `example.py` a script
that uses it.

In a virtual environment:

    python -m venv .venv
    .venv\Scripts\activate          (elsewhere: source .venv/bin/activate)
    pip install maturin pytest
    maturin develop
    pytest
    python example.py

`maturin develop` builds the module and installs it into the active
Python; run it again after changing the Rust code.  `maturin build
--release` makes a wheel to share.
