/* Declarations for cdemo.c (lesson 21). The Nim side names this header in
   its importc declarations so the generated C code sees the real types. */
#ifndef CDEMO_H
#define CDEMO_H

typedef struct {
    int x;
    int y;
} CPoint;

int c_add(int a, int b);
double c_mean(const double *xs, int n);
void c_map_ints(int *xs, int n, int (*f)(int));
int c_sum_of_squares(int n);
CPoint c_make_point(int x, int y);

#endif
