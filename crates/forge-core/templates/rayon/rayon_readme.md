# $NAME

Data parallelism with rayon: change `iter()` to `par_iter()` and the
work is shared among all cores.  It counts primes on one thread and on
all, then draws the Mandelbrot set into `mandelbrot.pgm`.

    cargo run --release      (the timings mean something in release)
    cargo test
