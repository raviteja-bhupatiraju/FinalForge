import std/unittest
import shared_nim

suite "shared-nim":
  test "version, add, fib":
    check libVersion() == 1
    check libAdd(2, 3) == 5
    check libAdd(int64.high, 1) == int64.low
    check libFib(10) == 55
    check libFib(93) == 12200160415121876738'u64

  test "checksum is FNV-1a":
    let abc = "abc"
    check libChecksum(cast[ptr UncheckedArray[uint8]](abc.cstring), 3) == 0x1a47e90b'u32
    check libChecksum(nil, 0) == 2166136261'u32

  test "word_count":
    let text = "a b  c"
    check libWordCount(cast[ptr UncheckedArray[uint8]](text.cstring), csize_t(text.len)) == 3
    check libWordCount(nil, 0) == 0

  test "stats and its error codes":
    var values = [1.0, 2.0, 3.0]
    let p = cast[ptr UncheckedArray[cdouble]](addr values[0])
    var stats: Stats
    check libStats(p, 3, addr stats) == 0
    check (stats.min, stats.max, stats.mean) == (1.0, 3.0, 2.0)
    check libStats(p, 0, addr stats) == 1
    check libStats(nil, 3, addr stats) == 2
    check libStats(p, 3, nil) == 2

  test "counter":
    let c = libCounterNew(5)
    check c != nil
    check (libCounterNext(c), libCounterNext(c), libCounterNext(c)) == (5'i64, 6'i64, 7'i64)
    libCounterFree(c)
    libCounterFree(nil)

  test "greet and string_free":
    let text = libGreet("Nim")
    check $text == "Hello, Nim!"
    libStringFree(text)
    let anyone = libGreet(nil)
    check $anyone == "Hello, world!"
    libStringFree(anyone)
    libStringFree(nil)
