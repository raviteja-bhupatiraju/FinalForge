# $NAME

A calculator with a hand-written parser: `src/calc.rs` splits the line
into tokens, then a recursive-descent parser (a method per grammar rule)
works out the value with the right precedence.

    cargo run                        (a read-eval-print loop)
    cargo run -- "2 * (3 + 4) ^ 2"
    cargo test

In the loop: `x = 2^10`, `x / 4`, `sqrt(ans)`, `max(1, 5, 3)`.  Errors
point at the place.  To add an operator, add a rule (a method) at its
precedence level; to add a function, a line in `call`.
