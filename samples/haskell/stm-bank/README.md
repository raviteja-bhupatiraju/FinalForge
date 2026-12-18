# STM: Bank and Philosophers

Locks are famously hard: deadlocks, forgotten unlocks, ordering rules nobody remembers.
Haskell's answer is *software transactional memory*: write the operation as if you were the only
thread, wrap it in `atomically`, and the runtime makes it all-or-nothing.  Needs the `stm`
and `async` packages (cabal downloads them the first time; hspec for tests).

* `src/Bank.hs`: accounts are `TVar Int`.  `transfer` blocks with `retry` when funds are
  short and wakes up when the balance changes; `tryTransfer` uses `orElse` to give up
  instead; `total` reads all balances in one consistent snapshot.
* `src/Philosophers.hs`: the dining philosophers.  Taking both forks is one transaction
  (`takeTMVar left >> takeTMVar right`), so deadlock is impossible by construction.
* `app/Main.hs`: eight threads shuffle money for 16,000 transfers and the total stays at
  5000; a blocked transfer wakes on deposit; five philosophers eat 30 meals each.
  The executable is built with `-threaded` and `-N4`, so the threads really run in parallel.
* `test/Spec.hs` (hspec): behavior, the conserved total under contention, blocking, and a
  timeout around the philosophers (a deadlock would fail the test instead of hanging).

## Run it

Press F9 to build and run (the program uses 4 cores). Run the tests from the Test Explorer (or `cabal test`).

## How to read it

Read `transfer` as ordinary code. There is no lock anywhere; `retry` is the only coordination
you write.  Then ask: what would you need in Java to make "check balance, then subtract, then
add" atomic across two accounts, and to wake a waiting thread? Read `tryTransfer`: composing
two alternatives is one operator.

## Try this

1. Add `transferAll :: Account -> Account -> STM ()` that moves everything and `retry`s when the
   account is empty.
2. Make a deliberately broken `dineNaive` that takes the left fork in one transaction and the
   right fork in another. With a small `threadDelay` between them, watch it hang (run it with
   `timeout`), then explain why STM's version cannot.
3. Add an `interest :: [Account] -> STM ()` that runs while transfers happen. Check that
   `total` is still consistent.
4. Replace `TVar Int` with `TVar (Int, [String])` to keep a transaction history per account.
