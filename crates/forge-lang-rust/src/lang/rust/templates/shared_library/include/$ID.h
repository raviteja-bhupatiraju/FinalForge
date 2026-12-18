/* $ID.h: the C interface of the $NAME shared library.
 *
 * Link with the import library (Windows: $ID.dll.lib) or -l$ID (Linux), and keep the library next to the
 * program (Windows: $ID.dll; Linux: lib$ID.so).
 *
 * Ownership:  memory is freed by the side that allocated it.  `$ID_greet` returns a string the caller
 *             releases with `$ID_string_free` (never `free`).  `$ID_counter_new` returns a handle the caller
 *             releases with `$ID_counter_free`.  Everything else is borrowed for the duration of the call.
 * Threads:    all functions are thread-safe.  One counter handle may be shared (its increment is atomic);
 *             do not free it while another thread still uses it.
 * Errors:     no panic or exception crosses this boundary; a panic inside becomes an error value
 *             (0, NULL or status 3).  Pointers passed in are not validated beyond NULL.
 */
#ifndef $ID_H
#define $ID_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Minimum, maximum and mean of a set of numbers. */
typedef struct $ID_Stats {
    double min;
    double max;
    double mean;
} $ID_Stats;

/* An opaque counter; create with $ID_counter_new, release with $ID_counter_free. */
typedef struct $ID_Counter $ID_Counter;

/* The interface version: 1. */
uint32_t $ID_version(void);

/* a + b, wrapping on overflow. */
int64_t $ID_add(int64_t a, int64_t b);

/* The n-th Fibonacci number (fib(0) = 0, fib(1) = 1); exact up to n = 93, wraps modulo 2^64 beyond. */
uint64_t $ID_fib(uint32_t n);

/* Adler-32 (RFC 1950) of `len` bytes; the checksum of no bytes is 1.  `data` may be NULL when len is 0. */
uint32_t $ID_checksum(const uint8_t* data, size_t len);

/* The number of words in `len` bytes of UTF-8 text: runs of bytes that are not ASCII whitespace.
 * NULL or len 0 gives 0. */
size_t $ID_word_count(const char* utf8, size_t len);

/* Fills `out` with the statistics of `count` numbers.
 * Returns 0 on success, 1 when count is 0 (out is untouched), 2 when `out` or (with count > 0) `values`
 * is NULL, 3 on an internal error. */
int $ID_stats(const double* values, size_t count, $ID_Stats* out);

/* A new counter whose first value is `start`; NULL if it cannot be allocated.  Release with $ID_counter_free. */
$ID_Counter* $ID_counter_new(int64_t start);

/* The counter's current value, then adds 1 (so start, start + 1, ...).  NULL gives 0. */
int64_t $ID_counter_next($ID_Counter* counter);

/* Releases a counter; NULL is a no-op.  Do not use the handle afterwards. */
void $ID_counter_free($ID_Counter* counter);

/* "Hello, <name>!" as a new NUL-terminated UTF-8 string ("world" when name is NULL; invalid UTF-8 is
 * replaced by U+FFFD).  Returns NULL on failure.  The caller releases it with $ID_string_free. */
char* $ID_greet(const char* name);

/* Releases a string returned by $ID_greet; NULL is a no-op. */
void $ID_string_free(char* s);

#ifdef __cplusplus
}
#endif

#endif /* $ID_H */
