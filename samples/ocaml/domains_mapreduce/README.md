# Parallel Map-Reduce with Domains

OCaml 5 can run code on several cores at once. The functional style makes this almost easy: if your
functions do not change shared data, you can run them anywhere, in any order, and combine the answers.
This sample times three classic jobs sequentially and in parallel, and shows what to do when you *must* share.

## Run it

F9 builds and runs `bin/main.ml`. It prints timings (they depend on your machine; the answers do not).
`dune test` checks that parallel and sequential results are identical.

## How to read `lib/mapreduce.ml`

1. `with_pool` - a pool of domains (`domainslib`), always torn down.
2. `count_primes_par` - `parallel_for_reduce`: a loop whose results are combined with `( + )`.
3. `word_count_par` - the textbook shape: each chunk counts into its own `Map`, then the partial maps are
   `merge`d. No shared mutable table, no locks.
4. `estimate_pi` - randomness without races: every chunk seeds its own `Random.State`, so the answer does
   not depend on the number of cores.
5. `count_with_atomic` / `count_with_mutex` - when sharing is unavoidable.

## Try this

* Run with fewer domains (change `default_domains`) and watch the speed-up change. Why does it flatten out?
* Replace `Atomic.incr` with a plain `ref` and `incr`. What do you get? (Run it a few times.)
* Parallelize a merge sort with `T.async` for the two halves; stop splitting under ~10,000 elements.
* Make `word_count_par` use `parallel_for_reduce` with `merge` as the reducer.
