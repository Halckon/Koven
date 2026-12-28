// Expose the entire product using PLB2's own functions and allocation.
#include <stdio.h>
#include <stdlib.h>
#define main plb2_main
#include "matmul.c"
#undef main

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    int n = atoi(argv[1]);
    if (n < 1 || n > 256) return 2;
    double **a = mat_gen(n), **b = mat_gen(n);
    double **c = mat_mul(n, n, a, n, b);
    for (int i = 0; i < n; i++) {
        for (int j = 0; j < n; j++) printf("%.17g\n", c[i][j]);
    }
    mat_free(c);
    mat_free(b);
    mat_free(a);
    return 0;
}
