## Lesson 23: Threads, channels, locks and atomics
## ===============================================
##
## Threads run code in parallel on several CPU cores. Nim 2 enables thread
## support by default (`--threads:on`), and with ARC/ORC every thread shares
## one heap, so data can be moved between threads cheaply.
##
## The building blocks in the standard library:
##
## * `std/typedthreads`: `Thread[T]`, `createThread(t, proc, arg)`,
##   `joinThread(t)`. The thread proc takes one argument of type T (use a
##   tuple or object for several values).
## * `Channel[T]` (built into `system`): a thread-safe queue. `send` copies
##   the message (deep copy), `recv` blocks until a message arrives,
##   `tryRecv` does not block.
## * `std/locks`: `Lock` (a mutex) with `acquire`/`release` or the
##   `withLock` template, and `Cond` (condition variable) for "wait until".
## * `std/atomics`: `Atomic[T]` with `load`, `store`, `fetchAdd`... for
##   lock-free counters and flags.
##
## Safety rules the compiler enforces:
##
## * A thread proc must be `{.thread.}`, which implies `{.gcsafe.}`: it may
##   not touch global variables holding GC-managed memory (strings, seqs,
##   refs, closures), directly or through procs it calls, because two
##   threads using the same seq at once would corrupt it. Globals of plain
##   types (ints, arrays of ints, Locks, Channels, Atomics) are allowed; it
##   is your job to synchronize them.
## * `{.guard: lock.}` on a global makes the compiler require that every
##   access happens inside `withLock lock:`.
##
## Higher-level options: `std/threadpool` (`spawn`) is deprecated. For task
## parallelism use the nimble packages `malebolgia` (structured
## concurrency: `m.spawn` inside a `createMaster` block) or `taskpools`
## (from Status). `std/isolation` (`isolate`) helps move data between
## threads without copying.

const tryExercises {.booldefine.} = false

import std/[unittest, typedthreads, locks, atomics]

# ---------------------------------------------------------------------------
# Creating and joining threads
# ---------------------------------------------------------------------------
# Each worker computes a partial sum and writes it into its own slot of a
# global array of ints. Different slots: no synchronization needed.

var partials: array[4, int]

proc sumWorker(args: tuple[slot, lo, hi: int]) {.thread.} =
  var s = 0
  for i in args.lo..args.hi: s += i
  partials[args.slot] = s

proc threadExamples(): seq[string] =
  var threads: array[4, Thread[tuple[slot, lo, hi: int]]]
  # Sum 1..1_000_000 in four chunks of 250_000.
  for i in 0..3:
    createThread(threads[i], sumWorker, (i, i * 250_000 + 1, (i + 1) * 250_000))
  joinThreads(threads)                 # wait for all of them
  var total = 0
  for p in partials: total += p
  result.add $total
  result.add $(total == 1_000_000 * 1_000_001 div 2)

# ---------------------------------------------------------------------------
# Channels
# ---------------------------------------------------------------------------
# A Channel must outlive the threads using it; a global is the simplest
# place. Messages are deep-copied, so sending a string is safe.

var messages: Channel[string]

proc producer(count: int) {.thread.} =
  for i in 1..count:
    messages.send("message " & $i)
  messages.send("")                    # an empty string means "done"

proc channelExamples(): seq[string] =
  messages.open()
  var t: Thread[int]
  createThread(t, producer, 3)
  while true:
    let msg = messages.recv()          # blocks until a message arrives
    if msg.len == 0: break
    result.add msg
  joinThread(t)
  let (available, _) = messages.tryRecv()   # non-blocking: nothing left
  result.add "more: " & $available
  messages.close()

# ---------------------------------------------------------------------------
# Locks
# ---------------------------------------------------------------------------
# Several threads increment one counter. `counter += 1` is a read, an add
# and a write: without the lock, two threads could read the same old value
# and one increment would be lost. {.guard.} makes the compiler check that
# we only touch `counter` while holding `counterLock`.

var counterLock: Lock
var counter {.guard: counterLock.}: int

proc incrementMany(n: int) {.thread.} =
  for _ in 1..n:
    withLock counterLock:
      counter += 1

proc lockExamples(): seq[string] =
  initLock(counterLock)
  withLock counterLock:
    counter = 0
  var threads: array[4, Thread[int]]
  for i in 0..3: createThread(threads[i], incrementMany, 10_000)
  joinThreads(threads)
  withLock counterLock:
    result.add $counter
  result.add $compiles(counter += 1)  # outside withLock: rejected
  deinitLock(counterLock)

# ---------------------------------------------------------------------------
# Condition variables
# ---------------------------------------------------------------------------
# A Cond lets a thread sleep until another thread signals that something
# changed. Always wait in a loop that re-checks the condition (wake-ups can
# be spurious) and hold the lock while checking.

var readyLock: Lock
var readyCond: Cond
var ready {.guard: readyLock.}: bool
var payload: int                       # written before `ready` is set

proc preparer(value: int) {.thread.} =
  payload = value * 2
  withLock readyLock:
    ready = true
  signal(readyCond)

proc condExamples(): seq[string] =
  initLock(readyLock)
  initCond(readyCond)
  withLock readyLock:
    ready = false
  var t: Thread[int]
  createThread(t, preparer, 21)
  # Plain acquire/release work too, but only withLock tells the {.guard.}
  # checker that we hold the lock.
  withLock readyLock:
    while not ready:
      wait(readyCond, readyLock)       # releases the lock while sleeping
  joinThread(t)
  result.add "payload " & $payload
  deinitCond(readyCond)
  deinitLock(readyLock)

# ---------------------------------------------------------------------------
# Atomics
# ---------------------------------------------------------------------------
# For a simple shared counter, an atomic is cheaper than a lock.

var hits: Atomic[int]

proc hitMany(n: int) {.thread.} =
  for _ in 1..n:
    discard hits.fetchAdd(1)           # one indivisible read-modify-write

proc atomicExamples(): seq[string] =
  hits.store(0)
  var threads: array[4, Thread[int]]
  for i in 0..3: createThread(threads[i], hitMany, 25_000)
  joinThreads(threads)
  result.add $hits.load

# ---------------------------------------------------------------------------
# gcsafe: why globals need care
# ---------------------------------------------------------------------------

var sharedNames: seq[string]           # GC-managed memory
var plainNumbers: array[3, int]        # plain memory

proc gcsafeExamples(): seq[string] =
  result.add $compiles((proc (x: int) {.thread.} = sharedNames.add $x))
  result.add $compiles((proc (x: int) {.thread.} = plainNumbers[0] = x))

proc runExamples() =
  echo "== createThread / joinThreads =="
  for s in threadExamples(): echo "  ", s
  echo "\n== Channels =="
  for s in channelExamples(): echo "  ", s
  echo "\n== Locks =="
  for s in lockExamples(): echo "  ", s
  echo "\n== Condition variables =="
  for s in condExamples(): echo "  ", s
  echo "\n== Atomics =="
  for s in atomicExamples(): echo "  ", s
  echo "\n== gcsafe =="
  for s in gcsafeExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

var exerciseHits: Atomic[int]

proc countInThreads(nThreads, perThread: int): int =
  ## TODO: reset exerciseHits to 0, start nThreads threads that each add 1
  ## to exerciseHits `perThread` times, join them all and return the final
  ## value (nThreads * perThread).
  ## Hint: copy atomicExamples, but use a seq[Thread[int]] created with
  ## newSeq[Thread[int]](nThreads) and a worker proc of your own (declared
  ## {.thread.}, above this proc) that uses exerciseHits.
  result = 0

var squares: Channel[int]

proc squaresViaChannel(n: int): seq[int] =
  ## TODO: open the `squares` channel, start one thread that sends i * i for
  ## i in 1..n, receive exactly n values into result, join the thread and
  ## close the channel. squaresViaChannel(4) == @[1, 4, 9, 16].
  ## Hint: write a `proc sendSquares(n: int) {.thread.}` above this proc.
  result = @[]

when isMainModule:
  runExamples()
  echo ""

  suite "lesson23 examples":
    test "threads":
      check threadExamples() == @["500000500000", "true"]
    test "channels":
      check channelExamples() == @["message 1", "message 2", "message 3",
                                   "more: false"]
    test "locks":
      check lockExamples() == @["40000", "false"]
    test "condition variables":
      check condExamples() == @["payload 42"]
    test "atomics":
      check atomicExamples() == @["100000"]
    test "gcsafe":
      check gcsafeExamples() == @["false", "true"]

  suite "lesson23 exercises":
    test "exercise: countInThreads":
      when tryExercises:
        check countInThreads(4, 1000) == 4000
        check countInThreads(1, 5) == 5
      else:
        skip()
    test "exercise: squaresViaChannel":
      when tryExercises:
        check squaresViaChannel(4) == @[1, 4, 9, 16]
        check squaresViaChannel(1) == @[1]
      else:
        skip()
