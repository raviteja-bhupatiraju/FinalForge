/*
 * Calls every function of the library and prints the results.
 *
 * Build and run from the project folder, with the library built and copied
 * next to this file (build.sh / build.ps1 do all of it):
 *   Linux:   gcc -Iinclude examples/c/main.c -Lexamples/c -lshared_zig -Wl,-rpath,'$ORIGIN' -o examples/c/demo && examples/c/demo
 *   Windows: gcc -Iinclude examples/c/main.c examples/c/shared_zig.dll -o examples/c/demo.exe   (MinGW; the .dll beside the .exe)
 *            or, with an import library: cl /nologo /Iinclude examples\c\main.c /link examples\c\shared_zig.lib
 */
#include <stdio.h>

#include "shared_zig.h"

int main(void) {
    printf("version      = %u\n", (unsigned)shared_zig_version());
    printf("add(2, 3)    = %lld\n", (long long)shared_zig_add(2, 3));
    printf("fib(10)      = %llu\n", (unsigned long long)shared_zig_fib(10));

    printf("checksum     = 0x%08x\n", (unsigned)shared_zig_checksum((const uint8_t*)"abc", 3));
    printf("word_count   = %zu\n", shared_zig_word_count("a b  c", 6));

    const double values[] = {1, 2, 3};
    shared_zig_Stats stats;
    int rc = shared_zig_stats(values, 3, &stats);
    printf("stats        = rc %d, min %g, max %g, mean %g\n", rc, stats.min, stats.max, stats.mean);
    printf("stats empty  = rc %d\n", shared_zig_stats(values, 0, &stats));
    printf("stats null   = rc %d\n", shared_zig_stats(NULL, 3, &stats));

    shared_zig_Counter* counter = shared_zig_counter_new(5);
    const long long first = shared_zig_counter_next(counter);
    const long long second = shared_zig_counter_next(counter);
    const long long third = shared_zig_counter_next(counter);
    printf("counter      = %lld, %lld, %lld\n", first, second, third);
    shared_zig_counter_free(counter);
    shared_zig_counter_free(NULL); /* allowed */

    char* greeting = shared_zig_greet("Final Forge");
    printf("greet        = %s\n", greeting ? greeting : "(out of memory)");
    shared_zig_string_free(greeting);
    return 0;
}
