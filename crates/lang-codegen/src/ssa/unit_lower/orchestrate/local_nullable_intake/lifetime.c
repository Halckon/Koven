#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void test_drive(void);
static void *provider;
static void *roots[2];
static unsigned made, released, root_count, root_releases, provider_releases;
static unsigned run_count, reads;

void *test_alloc(size_t n) {
    void *p = malloc(n);
    assert(p);
    ++made;
    if (n == 2) {                    /* [true, false] List<Boolean> backing */
        assert(run_count == 1 && !provider && !root_count);
        provider = p;
    } else {
        assert(n == sizeof(int32_t) && run_count == 1 && provider);
        assert(root_count < 2 && p != provider && p != roots[0]);
        roots[root_count++] = p;
    }
    return p;
}

void test_reader_return(void *actual_backing) {
    assert(run_count == 1 && provider && root_count == 2 && !released);
    assert(!reads && roots[0] != roots[1] && actual_backing == roots[0]);
    int32_t actual;
    memcpy(&actual, actual_backing, sizeof actual);
    assert(actual == 1);
    ++reads;
}

void test_release(void *p) {
    if (!p) return;
    if (p == provider) {
        assert(root_releases == 2 && reads == 1 && !provider_releases);
        provider = NULL;
        ++provider_releases;
    } else {
        assert(reads == 1 && root_releases < 2 && p == roots[root_releases]);
        roots[root_releases++] = NULL;
    }
    ++released;
    free(p);
}

void test_run_return(void) {
    if (!run_count) {
        assert(!made && !released && !reads);     /* zero creates no closure */
    } else {
        assert(run_count == 1 && reads == 1 && root_count == 2 && root_releases == 2);
        assert(provider && !provider_releases);  /* Borrow does not retire caller storage */
    }
    ++run_count;
}

int main(void) {
    test_drive();
    assert(run_count == 2 && root_releases == 2 && provider_releases == 1 && made == released);
    puts("releases checked");
    return 0;
}
