/* The exported functions as a C program sees them: `zig build test` builds
 * and runs this against the shared library.  Exits non-zero on a failure. */
#include <stdio.h>
#include <string.h>

#include "$ID.h"

static int failures;

#define CHECK(cond) \
    do { \
        if (!(cond)) { \
            printf("FAILED line %d: %s\n", __LINE__, #cond); \
            failures++; \
        } \
    } while (0)

int main(void) {
    CHECK($ID_version() == 1);
    CHECK($ID_add(2, 3) == 5);
    CHECK($ID_add(-1, 1) == 0);
    CHECK($ID_fib(10) == 55);
    CHECK($ID_fib(0) == 0 && $ID_fib(1) == 1);
    CHECK($ID_checksum((const uint8_t*)"abc", 3) == 0x1a47e90bu);
    CHECK($ID_checksum(NULL, 0) == 2166136261u);
    CHECK($ID_word_count("a b  c", 6) == 3);
    CHECK($ID_word_count("", 0) == 0);

    const double values[] = {1, 2, 3};
    $ID_Stats stats = {0};
    CHECK($ID_stats(values, 3, &stats) == 0);
    CHECK(stats.min == 1 && stats.max == 3 && stats.mean == 2);
    CHECK($ID_stats(values, 0, &stats) == 1);
    CHECK($ID_stats(NULL, 3, &stats) == 2);
    CHECK($ID_stats(values, 3, NULL) == 2);

    $ID_Counter* counter = $ID_counter_new(5);
    CHECK(counter != NULL);
    CHECK($ID_counter_next(counter) == 5);
    CHECK($ID_counter_next(counter) == 6);
    CHECK($ID_counter_next(counter) == 7);
    $ID_counter_free(counter);
    $ID_counter_free(NULL);

    char* text = $ID_greet("Final Forge");
    CHECK(text != NULL && strcmp(text, "Hello, Final Forge!") == 0);
    $ID_string_free(text);
    $ID_string_free(NULL);

    printf(failures ? "%d check(s) failed\n" : "all checks passed\n", failures);
    return failures != 0;
}
