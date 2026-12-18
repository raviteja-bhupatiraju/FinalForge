/*
 * Calls every function of the library and prints the results.
 *
 * Build and run from the project folder, with the library built and copied
 * next to this file (build.sh / build.ps1 do all of it):
 *   Linux:   gcc -Iinclude examples/c/main.c -Lexamples/c -l$ID -Wl,-rpath,'$ORIGIN' -o examples/c/demo && examples/c/demo
 *   Windows: gcc -Iinclude examples/c/main.c examples/c/$ID.dll -o examples/c/demo.exe   (MinGW; the .dll beside the .exe)
 *            or, with an import library: cl /nologo /Iinclude examples\c\main.c /link examples\c\$ID.lib
 */
#include <stdio.h>

#include "$ID.h"

int main(void) {
    printf("version      = %u\n", (unsigned)$ID_version());
    printf("add(2, 3)    = %lld\n", (long long)$ID_add(2, 3));
    printf("fib(10)      = %llu\n", (unsigned long long)$ID_fib(10));

    printf("checksum     = 0x%08x\n", (unsigned)$ID_checksum((const uint8_t*)"abc", 3));
    printf("word_count   = %zu\n", $ID_word_count("a b  c", 6));

    const double values[] = {1, 2, 3};
    $ID_Stats stats;
    int rc = $ID_stats(values, 3, &stats);
    printf("stats        = rc %d, min %g, max %g, mean %g\n", rc, stats.min, stats.max, stats.mean);
    printf("stats empty  = rc %d\n", $ID_stats(values, 0, &stats));
    printf("stats null   = rc %d\n", $ID_stats(NULL, 3, &stats));

    $ID_Counter* counter = $ID_counter_new(5);
    const long long first = $ID_counter_next(counter);
    const long long second = $ID_counter_next(counter);
    const long long third = $ID_counter_next(counter);
    printf("counter      = %lld, %lld, %lld\n", first, second, third);
    $ID_counter_free(counter);
    $ID_counter_free(NULL); /* allowed */

    char* greeting = $ID_greet("Final Forge");
    printf("greet        = %s\n", greeting ? greeting : "(out of memory)");
    $ID_string_free(greeting);
    return 0;
}
