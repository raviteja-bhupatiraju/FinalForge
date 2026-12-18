/*
 * Calls every function of the $NAME library and prints the results.
 *
 * Build and run it next to the library (build.sh / build.ps1 do this for you):
 *   Linux:   gcc examples/c/main.c -Iinclude -Lexamples/c -l$ID -Wl,-rpath,'$ORIGIN' -o examples/c/main && examples/c/main
 *   Windows: gcc examples/c/main.c -Iinclude examples/c/$ID.dll -o examples/c/main.exe && examples\c\main.exe   (MinGW-w64)
 */
#include <stdio.h>
#include "$ID.h"

int main(void) {
    if ($ID_init() != 0) {
        fprintf(stderr, "$ID_init failed\n");
        return 1;
    }
    printf("version    = %u\n", $ID_version());
    printf("add(2, 3)  = %lld\n", (long long)$ID_add(2, 3));
    printf("fib(10)    = %llu\n", (unsigned long long)$ID_fib(10));

    const uint8_t bytes[] = {'a', 'b', 'c'};
    printf("checksum   = 0x%08x   (Adler-32 of \"abc\")\n", $ID_checksum(bytes, sizeof bytes));

    const char text[] = "a b  c";
    printf("word_count = %zu   (\"%s\")\n", $ID_word_count(text, sizeof text - 1), text);

    const double values[] = {1.0, 2.0, 3.0};
    $ID_Stats stats;
    int rc = $ID_stats(values, 3, &stats);
    printf("stats      = rc %d, min %g, max %g, mean %g\n", rc, stats.min, stats.max, stats.mean);
    printf("stats({})  = rc %d\n", $ID_stats(values, 0, &stats));
    printf("stats(NULL)= rc %d\n", $ID_stats(NULL, 3, &stats));

    $ID_Counter* counter = $ID_counter_new(5);
    long long first = $ID_counter_next(counter); /* separate statements: C leaves the order of arguments open */
    long long second = $ID_counter_next(counter);
    long long third = $ID_counter_next(counter);
    printf("counter    = %lld, %lld, %lld\n", first, second, third);
    $ID_counter_free(counter);
    $ID_counter_free(NULL); /* a no-op */

    char* greeting = $ID_greet("Ada");
    printf("greet      = %s\n", greeting);
    $ID_string_free(greeting); /* the library's free, not free() */
    $ID_shutdown();
    return 0;
}
