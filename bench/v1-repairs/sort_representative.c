#include <stdlib.h>
#include <stdio.h>
#include "text.h"

static int equal_keys(const void *left, const void *right) {
    (void)left;
    (void)right;
    return 0;
}

int main(void) {
    struct line rows[512];
    for (size_t size = 2; size <= 512; ++size) {
        for (size_t i = 0; i < size; ++i)
            rows[i] = (struct line){ NULL, i };
        qsort(rows, size, sizeof(*rows), equal_keys);
        printf("%zu %zu\n", size, rows[0].len);
    }
    return 0;
}
