// Matched control, not the upstream PLB2 program. Mirror matmul.ko's
// contiguous layout, 4x4 accumulators, increasing k and scalar fringe.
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
    int edge = n - n % 4;
    for (int i = 0; i < edge; i += 4) {
        int r0 = i*n, r1 = r0+n, r2 = r1+n, r3 = r2+n;
        for (int j = 0; j < edge; j += 4) {
            double s00 = 0, s01 = 0, s02 = 0, s03 = 0;
            double s10 = 0, s11 = 0, s12 = 0, s13 = 0;
            double s20 = 0, s21 = 0, s22 = 0, s23 = 0;
            double s30 = 0, s31 = 0, s32 = 0, s33 = 0;
            for (int k = 0; k < n; ++k) {
                int base = k*n+j;
                double a0 = a[r0+k], a1 = a[r1+k], a2 = a[r2+k], a3 = a[r3+k];
                double b0 = b[base], b1 = b[base+1], b2 = b[base+2], b3 = b[base+3];
                s00 += a0*b0; s01 += a0*b1; s02 += a0*b2; s03 += a0*b3;
                s10 += a1*b0; s11 += a1*b1; s12 += a1*b2; s13 += a1*b3;
                s20 += a2*b0; s21 += a2*b1; s22 += a2*b2; s23 += a2*b3;
                s30 += a3*b0; s31 += a3*b1; s32 += a3*b2; s33 += a3*b3;
            }
            c[r0+j] = s00; c[r0+j+1] = s01; c[r0+j+2] = s02; c[r0+j+3] = s03;
            c[r1+j] = s10; c[r1+j+1] = s11; c[r1+j+2] = s12; c[r1+j+3] = s13;
            c[r2+j] = s20; c[r2+j+1] = s21; c[r2+j+2] = s22; c[r2+j+3] = s23;
            c[r3+j] = s30; c[r3+j+1] = s31; c[r3+j+2] = s32; c[r3+j+3] = s33;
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
