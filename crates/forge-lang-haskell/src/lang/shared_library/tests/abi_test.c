/*
 * Checks the exported functions of the $NAME library against known values.
 * Exits with 0 when every check passes. build.sh / build.ps1 compile and run it:
 *   gcc tests/abi_test.c -Iinclude -Lexamples/c -l$ID -Wl,-rpath,'$ORIGIN/../examples/c' -o tests/abi_test
 * Linking by name is itself the test that every symbol is exported.
 */
#include <stdio.h>
#include <string.h>
#include "$ID.h"

static int failures = 0;
#define CHECK(cond)                                                       \
    do {                                                                  \
        if (!(cond)) {                                                    \
            printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);        \
            failures++;                                                   \
        }                                                                 \
    } while (0)

int main(void) {
    if ($ID_init() != 0) {
        fprintf(stderr, "$ID_init failed\n");
        return 1;
    }
    CHECK($ID_version() == 1);
    CHECK($ID_add(2, 3) == 5);
    CHECK($ID_add(-7, 7) == 0);
    CHECK($ID_add(INT64_MAX, 1) == INT64_MIN);
    CHECK($ID_fib(0) == 0 && $ID_fib(1) == 1 && $ID_fib(10) == 55);
    CHECK($ID_fib(93) == 12200160415121876738ULL);

    CHECK($ID_checksum((const uint8_t*)"abc", 3) == 0x024D0127u);
    CHECK($ID_checksum(NULL, 0) == 1u);

    CHECK($ID_word_count("a b  c", 6) == 3);
    CHECK($ID_word_count("  \t\n ", 5) == 0);
    CHECK($ID_word_count("one", 3) == 1);
    CHECK($ID_word_count("a b c", 3) == 2); /* the length cuts the text: "a b" */
    CHECK($ID_word_count("h\xC3\xA9llo w\xC3\xB6rld", 13) == 2); /* UTF-8 */
    CHECK($ID_word_count(NULL, 0) == 0);

    const double values[] = {1.0, 2.0, 3.0};
    $ID_Stats s = {-1, -1, -1};
    CHECK($ID_stats(values, 3, &s) == 0);
    CHECK(s.min == 1.0 && s.max == 3.0 && s.mean == 2.0);
    $ID_Stats untouched = {-1, -1, -1};
    CHECK($ID_stats(values, 0, &untouched) == 1);
    CHECK($ID_stats(NULL, 3, &untouched) == 2);
    CHECK($ID_stats(values, 3, NULL) == 2);
    CHECK(untouched.min == -1 && untouched.max == -1 && untouched.mean == -1);

    $ID_Counter* c = $ID_counter_new(5);
    CHECK(c != NULL);
    CHECK($ID_counter_next(c) == 5 && $ID_counter_next(c) == 6 && $ID_counter_next(c) == 7);
    $ID_Counter* d = $ID_counter_new(-1);
    CHECK($ID_counter_next(d) == -1 && $ID_counter_next(c) == 8); /* independent */
    $ID_counter_free(c);
    $ID_counter_free(d);
    $ID_counter_free(NULL);

    char* g = $ID_greet("Ada");
    CHECK(g != NULL && strcmp(g, "Hello, Ada!") == 0);
    $ID_string_free(g);
    g = $ID_greet("J\xC3\xBCrgen");
    CHECK(g != NULL && strcmp(g, "Hello, J\xC3\xBCrgen!") == 0);
    $ID_string_free(g);
    g = $ID_greet(NULL);
    CHECK(g != NULL && strcmp(g, "Hello, world!") == 0);
    $ID_string_free(g);
    $ID_string_free(NULL);
    $ID_shutdown();

    if (failures == 0) printf("$NAME: all ABI checks passed\n");
    return failures == 0 ? 0 : 1;
}
