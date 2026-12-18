## Lesson 22: async/await with asyncdispatch
## =========================================
##
## Asynchronous programming lets ONE thread juggle many tasks that spend most
## of their time waiting: network requests, timers, file or socket I/O.
## Instead of blocking, a task says "wake me when this is ready" and the
## event loop runs something else meanwhile. This is the model of
## JavaScript, Python's asyncio and C#'s async/await.
##
## In Nim's standard library (`std/asyncdispatch`):
##
## * `proc fetch(): Future[string] {.async.}` declares an async proc. The
##   `{.async.}` pragma is a macro that rewrites the body into a state
##   machine (a closure iterator, lesson 10). Calling it starts it and
##   returns a `Future[string]` immediately.
## * `await f` inside an async proc suspends until the future completes and
##   gives its value (or re-raises its exception).
## * `waitFor f` runs the event loop until f completes: the bridge from
##   ordinary code into async code (use it at the top level, not inside
##   async procs).
## * `sleepAsync(ms)` is a timer future; `all(futures)` completes when all
##   of them have; `asyncCheck f` runs a future in the background and turns
##   an unhandled error into a crash rather than silently losing it.
##
## Async is concurrency, not parallelism: everything runs on one thread, so
## there are no data races, but a CPU-heavy proc blocks every other task.
## For parallel CPU work use threads (lesson 23).
##
## Besides asyncdispatch there is `chronos`, a popular third-party async
## library (nimble install chronos) with stricter error handling and
## cancellation. The concepts carry over.

const tryExercises {.booldefine.} = false

import std/[unittest, asyncdispatch, strutils]

# ---------------------------------------------------------------------------
# A first async proc
# ---------------------------------------------------------------------------

proc slowSquare(x: int, delayMs: int): Future[int] {.async.} =
  await sleepAsync(delayMs)    # yields to the event loop while waiting
  return x * x

proc basicExamples(): seq[string] =
  let f = slowSquare(7, 10)    # starts running; returns a Future at once
  result.add "finished before waitFor: " & $f.finished
  result.add "result: " & $waitFor(f)
  result.add "finished after waitFor: " & $f.finished

# ---------------------------------------------------------------------------
# Concurrency: interleaving tasks
# ---------------------------------------------------------------------------
# Three tasks with different delays run at the same time on one thread.
# The log shows they finish in delay order, not start order, and the total
# time is about the longest delay, not the sum.

var events: seq[string]

proc worker(name: string, delayMs: int): Future[string] {.async.} =
  events.add "start " & name
  await sleepAsync(delayMs)
  events.add "end " & name
  return name.toUpperAscii

proc concurrencyExamples(): seq[string] =
  events.setLen 0
  let futures = @[worker("slow", 60), worker("fast", 10), worker("mid", 30)]
  let results = waitFor all(futures)         # Future[seq[string]]
  result.add events.join(", ")
  result.add $results                        # in the order of `futures`

# Sequential vs concurrent awaits inside an async proc:
proc sequential(): Future[seq[string]] {.async.} =
  events.setLen 0
  let a = await worker("a", 10)              # waits for a to finish...
  let b = await worker("b", 10)              # ...before starting b
  return @[a, b]

proc concurrent(): Future[seq[string]] {.async.} =
  events.setLen 0
  let fa = worker("a", 20)                   # start both first...
  let fb = worker("b", 10)
  let a = await fa                           # ...then wait for both
  let b = await fb
  return @[a, b]

proc orderExamples(): seq[string] =
  discard waitFor sequential()
  result.add events.join(", ")
  discard waitFor concurrent()
  result.add events.join(", ")

# ---------------------------------------------------------------------------
# Errors
# ---------------------------------------------------------------------------
# An exception inside an async proc is stored in its Future. `await` (or
# `waitFor`) re-raises it, so ordinary try/except works across awaits.
# `f.failed` and `f.readError` inspect a finished future without raising.
#
# In debug builds asyncdispatch appends an "Async traceback" (the chain of
# awaits that led to the error) to the exception message, which is great
# when debugging. The examples keep only the first line, the original
# message, so the output stays short.

proc firstLine(s: string): string = s.splitLines()[0]

proc mayFail(fail: bool): Future[int] {.async.} =
  await sleepAsync(5)
  if fail:
    raise newException(IOError, "connection reset")
  return 1

proc caller(fail: bool): Future[string] {.async.} =
  try:
    let v = await mayFail(fail)
    return "got " & $v
  except IOError as e:
    return "handled: " & e.msg.firstLine

proc errorExamples(): seq[string] =
  result.add waitFor caller(false)
  result.add waitFor caller(true)
  let f = mayFail(true)
  try:
    discard waitFor f
  except IOError:
    result.add "waitFor re-raised"
  result.add $f.failed & " " & f.readError.msg.firstLine

# ---------------------------------------------------------------------------
# Futures by hand
# ---------------------------------------------------------------------------
# `newFuture[T]()` creates a future you complete yourself, which is how you
# adapt callback-based APIs to async. `callback=` runs code on completion.

proc manualExamples(): seq[string] =
  let f = newFuture[string]("manual")
  var log: seq[string]
  f.callback = proc (fut: Future[string]) =
    log.add "callback saw " & fut.read
  f.complete("done")              # completes it (callback runs soon after)
  result.add waitFor f
  poll(1)                         # let the event loop run pending callbacks
  result.add log

proc runExamples() =
  echo "== Basics =="
  for s in basicExamples(): echo "  ", s
  echo "\n== Concurrency =="
  for s in concurrencyExamples(): echo "  ", s
  echo "\n== Sequential vs concurrent awaits =="
  for s in orderExamples(): echo "  ", s
  echo "\n== Errors =="
  for s in errorExamples(): echo "  ", s
  echo "\n== Futures by hand =="
  for s in manualExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc delayedDouble(x: int): Future[int] {.async.} =
  ## TODO: wait 5 ms with sleepAsync, then return x * 2.
  return 0

proc sumOfSquares(xs: seq[int]): Future[int] {.async.} =
  ## TODO: start slowSquare(x, 5) for every x CONCURRENTLY, await them all
  ## with `all`, and return the sum: sumOfSquares(@[1, 2, 3]) == 14.
  ## Hint: build a seq[Future[int]], then `let values = await all(futs)`.
  return 0

proc fetchOr(fail: bool, fallback: string): Future[string] {.async.} =
  ## TODO: await mayFail(fail); return "ok" on success, or `fallback` if it
  ## raises an IOError.
  return ""

when isMainModule:
  runExamples()
  echo ""

  suite "lesson22 examples":
    test "basics":
      check basicExamples() == @["finished before waitFor: false",
        "result: 49", "finished after waitFor: true"]
    test "concurrency":
      check concurrencyExamples() == @[
        "start slow, start fast, start mid, end fast, end mid, end slow",
        "@[\"SLOW\", \"FAST\", \"MID\"]"]
    test "sequential vs concurrent":
      check orderExamples() == @["start a, end a, start b, end b",
                                 "start a, start b, end b, end a"]
    test "errors":
      check errorExamples() == @["got 1", "handled: connection reset",
        "waitFor re-raised", "true connection reset"]
    test "manual futures":
      check manualExamples() == @["done", "callback saw done"]

  suite "lesson22 exercises":
    test "exercise: delayedDouble":
      when tryExercises:
        check waitFor(delayedDouble(21)) == 42
      else:
        skip()
    test "exercise: sumOfSquares":
      when tryExercises:
        check waitFor(sumOfSquares(@[1, 2, 3])) == 14
        check waitFor(sumOfSquares(@[])) == 0
      else:
        skip()
    test "exercise: fetchOr":
      when tryExercises:
        check waitFor(fetchOr(false, "fallback")) == "ok"
        check waitFor(fetchOr(true, "fallback")) == "fallback"
      else:
        skip()
