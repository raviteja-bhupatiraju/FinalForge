/* greet.c: the implementation of greet.h, compiled by build.zig with Zig's
 * bundled C compiler (clang) and linked into lesson 20. */
#include <stdio.h>
#include <string.h>

#include "greet.h"

int greet_add(int a, int b) { return a + b; }

int greet_format(char *buf, size_t cap, const char *name) {
    return snprintf(buf, cap, "Hello, %s!", name);
}

size_t greet_length(const char *s) { return strlen(s); }

static int abs_int(int v) { return v < 0 ? -v : v; }

int greet_manhattan(const greet_point *a, const greet_point *b) {
    return abs_int(a->x - b->x) + abs_int(a->y - b->y);
}

int greet_sum_mapped(int n, int (*f)(int)) {
    int total = 0;
    for (int i = 0; i < n; i++) total += f(i);
    return total;
}

int greet_call_zig(int x) { return zig_triple(x); }
