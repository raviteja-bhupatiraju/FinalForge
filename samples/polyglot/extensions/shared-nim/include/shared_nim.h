/*
 * shared-nim: a shared library with a C ABI (header).
 *
 * Link against the library built by this project: libshared_nim.so on Linux,
 * shared_nim.dll (with its import library shared_nim.lib) on Windows.  Every function
 * has the C calling convention and nothing crosses the boundary but plain
 * integers, floats, pointers and the structs below.
 *
 * Errors: functions return a code (the 0 / 1 / 2 of shared_nim_stats) or NULL.
 * Nothing throws and nothing panics across the boundary.
 *
 * Threads: functions without a handle are pure and may be called from any
 * thread at once.  A shared_nim_Counter is not synchronized: use one handle from
 * one thread at a time (or lock around it).  Distinct handles are
 * independent.
 *
 * Ownership: the caller owns what a function returns and releases it
 * with the matching function (shared_nim_counter_free, shared_nim_string_free), never
 * with free().  The library never keeps a pointer the caller passed in
 * after the call returns.
 */
#ifndef shared_nim_H
#define shared_nim_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Result of shared_nim_stats. */
typedef struct shared_nim_Stats {
    double min;
    double max;
    double mean;
} shared_nim_Stats;

/** An opaque counter; made by shared_nim_counter_new, released by shared_nim_counter_free. */
typedef struct shared_nim_Counter shared_nim_Counter;

/** The ABI version of this library (1). */
uint32_t shared_nim_version(void);

/** a + b, wrapping on overflow (two's complement). */
int64_t shared_nim_add(int64_t a, int64_t b);

/** The n-th Fibonacci number (fib(0) = 0, fib(1) = 1); wraps modulo 2^64 past fib(93). */
uint64_t shared_nim_fib(uint32_t n);

/** FNV-1a (32 bits) of the len bytes at data.  data may be NULL when len is 0. */
uint32_t shared_nim_checksum(const uint8_t* data, size_t len);

/**
 * The number of words (runs of bytes other than ASCII whitespace) in the
 * len bytes of UTF-8 text at utf8.  The text need not be NUL-terminated.
 */
size_t shared_nim_word_count(const char* utf8, size_t len);

/**
 * Minimum, maximum and mean of count doubles.  Fills *out and returns 0;
 * returns 1 when count is 0 and 2 when values or out is NULL (*out is
 * left alone in both cases).
 */
int shared_nim_stats(const double* values, size_t count, shared_nim_Stats* out);

/** A new counter whose first shared_nim_counter_next result is start.  NULL if out of memory. */
shared_nim_Counter* shared_nim_counter_new(int64_t start);

/** The counter's current value, then advances it by one.  c must not be NULL. */
int64_t shared_nim_counter_next(shared_nim_Counter* c);

/** Releases a counter.  NULL is allowed and does nothing; the handle is invalid afterwards. */
void shared_nim_counter_free(shared_nim_Counter* c);

/**
 * "Hello, <name>!" as a new NUL-terminated UTF-8 string ("world" when
 * name is NULL).  The caller owns it and releases it with
 * shared_nim_string_free, exactly once.  NULL if out of memory.
 */
char* shared_nim_greet(const char* name);

/** Releases a string returned by this library.  NULL is allowed and does nothing. */
void shared_nim_string_free(char* s);

#ifdef __cplusplus
}
#endif

#endif /* shared_nim_H */
