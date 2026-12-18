/* Calls every function of the library and prints the results.
 *
 * Build (the library, its header and this file; build.sh / build.ps1 do it and run the program):
 *   Linux:   cc -Iinclude examples/c/main.c -Lexamples -l$ID -Wl,-rpath,'$ORIGIN' -o examples/main
 *   Windows: cl /nologo /I include examples\c\main.c /Fe:examples\main.exe examples\$ID.dll.lib
 * with the library copied into examples/ (lib$ID.so, or $ID.dll and $ID.dll.lib).
 */
#include <stdio.h>
#include <string.h>

#include "$ID.h"

int main(void) {
    const char* text = "a b  c";
    const double values[] = {1.0, 2.0, 3.0};
    $ID_Stats st = {0};

    printf("version      = %u\n", (unsigned)$ID_version());
    printf("add(2, 3)    = %lld\n", (long long)$ID_add(2, 3));
    printf("fib(10)      = %llu\n", (unsigned long long)$ID_fib(10));
    printf("checksum     = 0x%08x\n", (unsigned)$ID_checksum((const uint8_t*)"abc", 3));
    printf("word_count   = %zu\n", $ID_word_count(text, strlen(text)));

    int rc = $ID_stats(values, 3, &st);
    printf("stats        = rc %d, min %g, max %g, mean %g\n", rc, st.min, st.max, st.mean);
    printf("stats(empty) = rc %d\n", $ID_stats(values, 0, &st));
    printf("stats(NULL)  = rc %d\n", $ID_stats(NULL, 3, &st));

    $ID_Counter* counter = $ID_counter_new(5);
    long long a = $ID_counter_next(counter), b = $ID_counter_next(counter), c = $ID_counter_next(counter);
    printf("counter      = %lld %lld %lld\n", a, b, c);
    $ID_counter_free(counter);
    $ID_counter_free(NULL);

    char* greeting = $ID_greet("C");
    printf("greet        = %s\n", greeting ? greeting : "(null)");
    $ID_string_free(greeting);

    int ok = $ID_add(2, 3) == 5 && $ID_fib(10) == 55 && $ID_word_count(text, strlen(text)) == 3 &&
             rc == 0 && st.mean == 2.0 && a == 5 && c == 7;
    puts(ok ? "ok" : "FAILED");
    return ok ? 0 : 1;
}
