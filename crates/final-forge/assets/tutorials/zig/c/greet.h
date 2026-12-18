/* greet.h: a tiny C library used by lesson 20 (C interop).
 *
 * build.zig translates this header into a Zig module named "greet_c" and
 * compiles greet.c into the lesson's executable. */
#ifndef GREET_H
#define GREET_H

#include <stddef.h>

/* A plain C struct; Zig sees it as an `extern struct` with C layout. */
typedef struct {
    int x;
    int y;
} greet_point;

/* A simple #define constant; translate-c turns it into a Zig constant. */
#define GREET_VERSION 3

/* Adds two ints. */
int greet_add(int a, int b);

/* Writes "Hello, <name>!" into buf (at most cap bytes including the
 * terminating zero). Returns the length without the zero, like snprintf. */
int greet_format(char *buf, size_t cap, const char *name);

/* Returns the number of characters before the terminating zero. */
size_t greet_length(const char *s);

/* Manhattan distance between two points, passed by pointer. */
int greet_manhattan(const greet_point *a, const greet_point *b);

/* Calls back into a function pointer for each value of 0..n-1 and returns
 * the sum of the results. Lesson 20 passes a Zig function here. */
int greet_sum_mapped(int n, int (*f)(int));

/* Implemented in Zig (lesson 20 `export`s it) and called from C. */
int zig_triple(int x);

/* Calls zig_triple: C calling back into Zig. */
int greet_call_zig(int x);

#endif
