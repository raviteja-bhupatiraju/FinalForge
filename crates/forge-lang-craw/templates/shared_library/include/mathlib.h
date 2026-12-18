/* mathlib.h: the C ABI of the Craw shared library (mathlib.dll on Windows, libmathlib.so on Linux).
 *
 * Conventions
 *  - Every function returns a status: 0 = ok, 1 = failed. The result goes through the out pointer.
 *    After a failure, mathlib_last_error() describes it (per thread).
 *  - Integers are 64-bit (int64_t); "bool" results are int (1 or 0); text is NUL-terminated UTF-8.
 *  - Text returned by the library belongs to the library: release it with mathlib_string_free().
 *  - Handles are opaque numbers (never 0). Release each with its _free function, once.
 *  - Craw's state is per thread: call a handle's functions on the thread that created it.
 */
#ifndef MATHLIB_H
#define MATHLIB_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* "1.0": the version of this interface. Static; do not free. */
const char *mathlib_abi_version(void);

/* The message of the last failed call on this thread. Valid until the next call; do not free. */
const char *mathlib_last_error(void);

int32_t mathlib_add(int64_t a, int64_t b, int64_t *out);
int32_t mathlib_fib(int64_t n, int64_t *out);
int32_t mathlib_is_prime(int64_t n, int32_t *out);

/* The dot product of two arrays of len doubles. */
int32_t mathlib_dot(const double *xs, const double *ys, size_t len, double *out);

/* Upper-cases text and appends "!". *out must be released with mathlib_string_free(). */
int32_t mathlib_shout(const char *text, char **out);
void mathlib_string_free(char *s);

/* A counter held as an opaque handle. */
int32_t mathlib_counter_new(int64_t start, uint64_t *out_handle);
int32_t mathlib_counter_add(uint64_t handle, int64_t by, int64_t *out);
int32_t mathlib_counter_free(uint64_t handle);

#ifdef __cplusplus
}
#endif

#endif /* MATHLIB_H */
