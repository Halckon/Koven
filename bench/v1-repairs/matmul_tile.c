// Matched control, not the upstream PLB2 program. Mirror matmul.ko's
// contiguous layout, 8x8 accumulators, increasing k and scalar fringe.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static double *matrix(int n) {
    double scale = 1.0 / n / n;
    double *data = malloc(n * n * sizeof(*data));
    if (!data) exit(1);
    for (int k = 0; k < n * n; ++k) {
        int i = k / n, j = k % n;
        data[k] = scale * (i - j) * (i + j);
    }
    return data;
}

int main(int argc, char **argv) {
    int n = argc > 1 ? atoi(argv[1]) : 1500;
    int full = argc == 3 && !strcmp(argv[2], "--dump");
    if (n < 1 || n > 4096 || (argc > 2 && !full)) return 2;
    double *a = matrix(n), *b = matrix(n);
    double *c = calloc(n * n, sizeof(*c));
    if (!c) return 1;
    int edge = n - n % 8;
    for (int i = 0; i < edge; i += 8) {
        for (int j = 0; j < edge; j += 8) {
            double block[8][8] = {0};
            for (int k = 0; k < n; ++k) {
                int base = k*n+j;
                for (int r = 0; r < 8; ++r) {
                    double x = a[(i+r)*n+k];
                    for (int col = 0; col < 8; ++col)
                        block[r][col] += x * b[base+col];
                }
            }
            for (int r = 0; r < 8; ++r)
                for (int col = 0; col < 8; ++col)
                    c[(i+r)*n+j+col] = block[r][col];
        }
    }
    for (int i = 0; i < n; ++i) {
        for (int j = i < edge ? edge : 0; j < n; ++j) {
            double sum = 0;
            for (int k = 0; k < n; ++k) sum += a[i*n+k] * b[k*n+j];
            c[i*n+j] = sum;
        }
    }
    if (full) {
        for (int k = 0; k < n*n; ++k) printf("%.17g\n", c[k]);
    } else {
        printf("%f\n", c[(n/2)*n+n/2]);
    }
    free(c);
    free(b);
    free(a);
    return 0;
}
