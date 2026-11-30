#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void test_drive(void);
static void *roots[2];
static unsigned path, allocations, releases, reads, invokes;
static unsigned total_allocations, total_releases;

void *test_alloc(size_t bytes) {
    /* Distinct original List sizes identify their physical storage independently
       of allocator order. There is no heap allocation for the inline environment. */
    assert(path < 4 && (bytes == 4 || bytes == 8));
    unsigned side = bytes == 4 ? 0 : 1;
    void *p = malloc(bytes);
    assert(p && !roots[side] && p != roots[1 - side] && releases == 0);
    roots[side] = p;
    ++allocations;
    ++total_allocations;
    return p;
}

void test_reader(void *backing) {
    unsigned selected = path % 2;
    assert(path >= 2 && path < 4 && allocations == 2 && releases == 1);
    assert(!reads && !invokes && backing && backing == roots[selected]);
    int32_t actual;
    memcpy(&actual, backing, sizeof actual);
    assert(actual == (selected == 0 ? 11 : 22));
    ++reads;
}

void test_release(void *p) {
    assert(path < 4 && allocations == 2 && releases < 2 && p && !invokes);
    unsigned selected = path % 2;
    /* Unselected caller storage is always first. On a normal path the actual
       reader has completed before freeing the selected backing in invoke. */
    unsigned side = releases == 0 ? 1 - selected : selected;
    assert(p == roots[side]);
    assert(reads == (unsigned)(path >= 2 && releases == 1));
    roots[side] = NULL;
    ++releases;
    ++total_releases;
    free(p);
}

void test_invoke_return(void) {
    assert(path >= 2 && path < 4 && reads == 1 && !invokes);
    assert(releases == 2 && !roots[0] && !roots[1]);
    ++invokes;
}

void test_run_return(void) {
    assert(path < 4 && allocations == 2 && releases == 2 && !roots[0] && !roots[1]);
    assert(reads == (unsigned)(path >= 2) && invokes == reads);
    ++path;
    allocations = releases = reads = invokes = 0;
}

int main(void) {
    test_drive();
    assert(path == 4 && total_allocations == 8 && total_releases == 8);
    puts("four owned paths checked");
    return 0;
}
