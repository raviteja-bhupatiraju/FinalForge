# $NAME

A library tested with properties (proptest): instead of a few examples,
each test states something true of every input, like "decoding undoes
encoding", and proptest checks it on hundreds of random ones.

    cargo test

When a property fails, proptest shrinks the input to a smallest failing
case and saves it in `proptest-regressions/`, so it is tried first next
time.  Break `encode` on purpose to see it.
