#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct range_descriptor {
    const void *root;
    size_t begin, end;
};
void test_drive(void);
static void *other, *backing;
static unsigned round, allocs, releases, observed, in_consume;

void *test_range_alloc(size_t size) {
    assert(round < 2 && allocs < 2 && !releases && !observed && !in_consume);
    void *p = malloc(size);
    assert(p);
    if (size == sizeof(int32_t)) {
        assert(!other);
        other = p;
    } else {
        assert(size == 2 * sizeof(int32_t) && !backing && p != other);
        backing = p;
    }
    ++allocs;
    return p;
}

void test_range_consume_enter(void) {
    assert(round < 2 && !in_consume && backing && allocs == 2);
    assert((round == 0 && other && !observed && !releases)
           || (!other && observed == 1 && releases == 1));
    ++in_consume;
}

void test_range_release(void *actual) {
    assert(allocs == 2 && backing && releases < 2 && actual);
    if (actual == other) {
        assert(!releases && !observed && in_consume == (round == 0));
        other = NULL;
    } else {
        assert(actual == backing && !other && observed == 1 && in_consume && releases == 1);
        backing = NULL;
    }
    ++releases;
    free(actual);
}

void test_range_observer(const void *metadata) {
    assert(!other && backing && releases == 1 && !observed && !in_consume);
    struct range_descriptor view;
    memcpy(&view, metadata, sizeof view);
    assert(view.root && view.begin == 0 && view.end == 1);
    const void *actual_backing;
    memcpy(&actual_backing, view.root, sizeof actual_backing);
    assert(actual_backing == backing);
    int32_t actual;
    memcpy(&actual, actual_backing, sizeof actual);
    assert(actual == 7);
    ++observed;
}

void test_range_consume_return(void) {
    assert(in_consume == 1 && !other);
    --in_consume;
    if (backing) {
        assert(round == 0 && releases == 1 && !observed);
        return;
    }
    assert(releases == 2 && observed == 1);
    puts(round == 0 ? "true: callee other, observed and consumed original Range backing"
                    : "false: caller other, observed and consumed original Range backing");
    ++round;
    allocs = releases = observed = 0;
}

int main(void) {
    test_drive();
    assert(round == 2 && !other && !backing && !in_consume && !allocs && !releases);
    return 0;
}
