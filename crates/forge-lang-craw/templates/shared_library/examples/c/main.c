/* A C program that calls the Craw shared library.
 *
 * Build (after scripts/build.sh or scripts/build.ps1 has copied the library next to this file):
 *   Linux:          gcc main.c -I../../include -L. -lmathlib -Wl,-rpath,'$ORIGIN' -o main && ./main
 *   Windows, MinGW: gcc main.c -I../../include mathlib.dll -o main.exe && main.exe
 *   Windows, MSVC:  cl main.c /I..\..\include mathlib.dll.lib && main.exe
 * (MinGW links the .dll directly; MSVC links the import library mathlib.dll.lib that sits beside the .dll.)
 */
#include <stdio.h>
#include "mathlib.h"

static int check(int32_t status, const char *call) {
    if (status != 0) fprintf(stderr, "%s failed: %s\n", call, mathlib_last_error());
    return status;
}

int main(void) {
    printf("mathlib ABI %s\n", mathlib_abi_version());

    int64_t sum = 0, f = 0;
    int32_t prime = 0;
    if (check(mathlib_add(2, 40, &sum), "add") || check(mathlib_fib(50, &f), "fib") ||
        check(mathlib_is_prime(97, &prime), "is_prime"))
        return 1;
    printf("add(2, 40)  = %lld\n", (long long)sum);
    printf("fib(50)     = %lld\n", (long long)f);
    printf("is_prime(97) = %d\n", prime);

    double xs[] = {1.0, 2.0, 3.0}, ys[] = {4.0, 5.0, 6.0}, d = 0;
    if (check(mathlib_dot(xs, ys, 3, &d), "dot")) return 1;
    printf("dot         = %g\n", d);

    char *loud = NULL;
    if (check(mathlib_shout("hello from C", &loud), "shout")) return 1;
    printf("shout       = %s\n", loud);
    mathlib_string_free(loud); /* the library allocated it, so the library frees it */

    uint64_t counter = 0;
    int64_t value = 0;
    if (check(mathlib_counter_new(10, &counter), "counter_new")) return 1;
    mathlib_counter_add(counter, 5, &value);
    mathlib_counter_add(counter, 7, &value);
    printf("counter     = %lld\n", (long long)value);
    mathlib_counter_free(counter);

    /* A failure: a text function given no text. */
    if (mathlib_shout(NULL, &loud) != 0) printf("expected error: %s\n", mathlib_last_error());
    if (mathlib_counter_add(counter, 1, &value) != 0) printf("expected error: %s\n", mathlib_last_error());
    return 0;
}
