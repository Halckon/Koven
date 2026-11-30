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
static void *backing;
static const void *first_root;
static unsigned phase;

void *test_range_alloc(size_t size) {
    assert(phase == 0 && !backing && size == 2 * sizeof(int32_t));
    backing = malloc(size);
    assert(backing);
    ++phase;
    return backing;
}

static void same_root(const void *header) {
    const void *pointer;
    memcpy(&pointer, header, sizeof pointer);
    assert(backing && pointer == backing);
}

void test_range_forward(int stage, const void *actual_header) {
    assert((stage == 0 && phase == 1) || (stage == 1 && phase == 2));
    same_root(actual_header);
    if (stage == 0) first_root = actual_header;
    else assert(first_root == actual_header);
    ++phase;
}

void test_range_observer(const void *actual_metadata) {
    assert(phase == 3 && first_root);
    struct range_descriptor view;
    memcpy(&view, actual_metadata, sizeof view);
    assert(view.root == first_root && view.begin == 0 && view.end == 1);
    same_root(view.root);
    int32_t contents[2];
    memcpy(contents, backing, sizeof contents);
    assert(contents[view.begin] == 7 && contents[view.end] == 9);
    printf("slice: %d (excluded: %d); ", contents[view.begin], contents[view.end]);
    ++phase;
}

void test_range_consume_enter(void) {
    assert(phase == 4 && backing);
    ++phase;
}

void test_range_release(void *actual) {
    assert(phase == 5 && backing && actual == backing);
    backing = NULL;
    first_root = NULL;
    free(actual);
    ++phase;
}

void test_range_consume_return(void) {
    assert(phase == 6 && !backing);
    ++phase;
}

int main(void) {
    test_drive();
    assert(phase == 7);
    puts("one consume and release");
    return 0;
}
