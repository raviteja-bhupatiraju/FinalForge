/* The exported functions as a C program sees them: `zig build test` builds
 * and runs this against the shared library.  Exits non-zero on a failure. */
#include <stdio.h>
#include <string.h>

#include "shared_zig.h"

static int failures;

#define CHECK(cond) \
    do { \
        if (!(cond)) { \
            printf("FAILED line %d: %s\n", __LINE__, #cond); \
            failures++; \
        } \
    } while (0)

int main(void) {
    CHECK(shared_zig_version() == 1);
    CHECK(shared_zig_add(2, 3) == 5);
    CHECK(shared_zig_add(-1, 1) == 0);
    CHECK(shared_zig_fib(10) == 55);
    CHECK(shared_zig_fib(0) == 0 && shared_zig_fib(1) == 1);
    CHECK(shared_zig_checksum((const uint8_t*)"abc", 3) == 0x1a47e90bu);
    CHECK(shared_zig_checksum(NULL, 0) == 2166136261u);
    CHECK(shared_zig_word_count("a b  c", 6) == 3);
    CHECK(shared_zig_word_count("", 0) == 0);

    const double values[] = {1, 2, 3};
    shared_zig_Stats stats = {0};
    CHECK(shared_zig_stats(values, 3, &stats) == 0);
    CHECK(stats.min == 1 && stats.max == 3 && stats.mean == 2);
    CHECK(shared_zig_stats(values, 0, &stats) == 1);
    CHECK(shared_zig_stats(NULL, 3, &stats) == 2);
    CHECK(shared_zig_stats(values, 3, NULL) == 2);

    shared_zig_Counter* counter = shared_zig_counter_new(5);
    CHECK(counter != NULL);
    CHECK(shared_zig_counter_next(counter) == 5);
    CHECK(shared_zig_counter_next(counter) == 6);
    CHECK(shared_zig_counter_next(counter) == 7);
    shared_zig_counter_free(counter);
    shared_zig_counter_free(NULL);

    char* text = shared_zig_greet("Final Forge");
    CHECK(text != NULL && strcmp(text, "Hello, Final Forge!") == 0);
    shared_zig_string_free(text);
    shared_zig_string_free(NULL);

    printf(failures ? "%d check(s) failed\n" : "all checks passed\n", failures);
    return failures != 0;
}
