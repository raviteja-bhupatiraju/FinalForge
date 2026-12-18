cabal-version:      2.4
name:               $NAME
version:            0.1.0.0
synopsis:           A shared library with a C ABI, written in Haskell
build-type:         Simple
extra-source-files: include/$ID.h

common shared
    default-language: Haskell2010
    ghc-options:      -Wall
    build-depends:    base >=4.14 && <5, bytestring

-- The shared library: lib$ID.so on Linux, $ID.dll on Windows.
foreign-library $ID
    import:           shared
    type:             native-shared
    other-modules:    Exports, Logic
    hs-source-dirs:   src
    c-sources:        cbits/runtime.c
    include-dirs:     include
    ghc-options:      -threaded

-- Tests of the Haskell logic (the C ABI is tested by tests/abi_test.c).
test-suite $NAME-test
    import:           shared
    type:             exitcode-stdio-1.0
    main-is:          Spec.hs
    other-modules:    Logic
    hs-source-dirs:   tests, src
