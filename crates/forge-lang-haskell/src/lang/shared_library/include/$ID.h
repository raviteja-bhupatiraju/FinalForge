/*
 * $NAME: a shared library with a C ABI, written in Haskell.
 *
 * Linux:   lib$ID.so      Windows: $ID.dll
 * Link against it from C, C++, Rust, Python (ctypes), C# (P/Invoke), ...
 *
 * Conventions
 *   - Every symbol is prefixed `$ID_`. All functions use the C calling convention.
 *   - Strings are UTF-8. A `(pointer, length)` pair is not NUL-terminated;
 *     a lone `const char*` is.
 *   - Input pointers are borrowed for the duration of the call only: the library
 *     never keeps them and never writes through them (except `out` parameters).
 *   - Ownership: memory the library returns belongs to the library until you give
 *     it back with the matching function. Never release it with free() or delete:
 *     the library may use another allocator than your program.
 *         $ID_counter_new    -> $ID_counter_free
 *         $ID_greet          -> $ID_string_free
 *     Freeing NULL is a no-op. Using a handle or string after freeing it, or
 *     freeing it twice, is undefined behavior.
 *   - Error codes: $ID_stats returns 0 on success, 1 for an empty array,
 *     2 for a null pointer. The other functions cannot fail.
 *   - Runtime: this library contains the GHC runtime system. Call $ID_init() once,
 *     before any other function, and $ID_shutdown() after the last one (they wrap
 *     hs_init and hs_exit). The runtime cannot be restarted after shutdown.
 *   - Threads: the library is built with the threaded runtime, so every function may
 *     be called from any OS thread, and several at once. One counter may be shared
 *     between threads (do not free it while in use). Call $ID_init and $ID_shutdown
 *     from one thread (normally the main thread), never while another call is running.
 *   - Linux: the library needs GHC's shared libraries (libHS*.so) at run time; see README.md.
 *   - A Haskell exception that escapes an exported function terminates the process;
 *     the functions here do not throw.
 */
#ifndef $ID_H_INCLUDED
#define $ID_H_INCLUDED

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Starts the Haskell runtime. Call it once, on your main thread, before any other
 * function; it returns 0 on success. Calling it again is a no-op. */
int $ID_init(void);

/* Stops the runtime after the last call. No function may be called afterwards, and
 * the runtime cannot be started again in the same process. */
void $ID_shutdown(void);

/* The ABI version of this header: 1. */
uint32_t $ID_version(void);

/* a + b, wrapping around on overflow (two's complement). */
int64_t $ID_add(int64_t a, int64_t b);

/* The n-th Fibonacci number: fib(0) = 0, fib(1) = 1. Wraps modulo 2^64 above n = 93. */
uint64_t $ID_fib(uint32_t n);

/* The Adler-32 checksum (as in zlib) of `len` bytes. `data` may be NULL when len is 0
 * (the checksum of nothing is 1). */
uint32_t $ID_checksum(const uint8_t* data, size_t len);

/* The number of words in `len` bytes of UTF-8: runs of bytes other than the ASCII
 * whitespace characters (space, \t, \n, \v, \f, \r). `utf8` may be NULL when len is 0. */
size_t $ID_word_count(const char* utf8, size_t len);

/* Minimum, maximum and mean of an array of doubles. */
typedef struct $ID_Stats {
    double min;
    double max;
    double mean;
} $ID_Stats;

/* Fills *out from values[0 .. count-1]. Returns 0 on success, 1 when count is 0,
 * 2 when `values` or `out` is NULL (checked first). *out is untouched on an error. */
int $ID_stats(const double* values, size_t count, $ID_Stats* out);

/* An opaque counter. */
typedef struct $ID_Counter $ID_Counter;

/* A new counter whose first $ID_counter_next result is `start`. Release it with
 * $ID_counter_free. May return NULL if memory runs out. */
$ID_Counter* $ID_counter_new(int64_t start);

/* Returns the current value and advances the counter by one. Safe to call from
 * several threads on the same counter. Returns 0 for NULL. */
int64_t $ID_counter_next($ID_Counter* counter);

/* Releases the counter. NULL is a no-op. */
void $ID_counter_free($ID_Counter* counter);

/* "Hello, <name>!" as a new NUL-terminated UTF-8 string; "Hello, world!" when name is
 * NULL. The caller owns the result and releases it with $ID_string_free. */
char* $ID_greet(const char* name);

/* Releases a string returned by $ID_greet. NULL is a no-op. */
void $ID_string_free(char* s);

#ifdef __cplusplus
}
#endif

#endif /* $ID_H_INCLUDED */
