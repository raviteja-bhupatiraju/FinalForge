/* A small C file for lesson 21 (pragmas and the C FFI). The lesson compiles
   and links it with {.compile: "cdemo.c".}; it is not a lesson itself. */

#include "cdemo.h"

/* Implemented in Nim (lesson21_pragmas_ffi.nim) with {.exportc.}. */
extern int nim_square(int x);

int c_add(int a, int b) {
    return a + b;
}

double c_mean(const double *xs, int n) {
    double sum = 0.0;
    if (n <= 0) return 0.0;
    for (int i = 0; i < n; i++) sum += xs[i];
    return sum / n;
}

/* Calls a callback once per element, in place. */
void c_map_ints(int *xs, int n, int (*f)(int)) {
    for (int i = 0; i < n; i++) xs[i] = f(xs[i]);
}

/* Calls back into Nim. */
int c_sum_of_squares(int n) {
    int total = 0;
    for (int i = 1; i <= n; i++) total += nim_square(i);
    return total;
}

CPoint c_make_point(int x, int y) {
    CPoint p = { x, y };
    return p;
}
