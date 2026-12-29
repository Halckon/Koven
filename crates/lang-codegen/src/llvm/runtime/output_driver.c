/* SPEC-1337：以受控的 writev/write/poll/pause/abort 驱动 println 与 abort 报告 helper。 */
#define _DARWIN_C_SOURCE
#define _GNU_SOURCE
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/uio.h>
#include <unistd.h>

#ifndef MAP_ANON
#define MAP_ANON MAP_ANONYMOUS
#endif

#define CHECK(condition)                                              \
    do {                                                              \
        if (!(condition)) {                                           \
            fprintf(stderr, "line %d: %s\n", __LINE__, #condition);   \
            _exit(1);                                                 \
        }                                                             \
    } while (0)

/* 0 为成功。 */
extern int println_write(const void *, size_t);
extern void abort_report(const void *, size_t, const void *, size_t);
extern void abort_begin(void);
extern void abort_end(void);

static const char *mode;

/* println */
static unsigned char seen[64];
static size_t seen_length, delivered, huge_length;
static const unsigned char *huge_base;
static int calls;

ssize_t test_writev(int fd, const struct iovec *segments, int count) {
    CHECK(fd == STDOUT_FILENO && count == 2);
    const size_t total = segments[0].iov_len + segments[1].iov_len;
    ++calls;
    if (strcmp(mode, "huge") == 0) {
        CHECK(total > 0 && total <= INT_MAX);
        CHECK((const unsigned char *)segments[0].iov_base == huge_base + delivered);
        CHECK(delivered + segments[0].iov_len <= huge_length);
        if (delivered + segments[0].iov_len == huge_length) {
            CHECK(segments[1].iov_len == 1 && *(const char *)segments[1].iov_base == '\n');
        } else {
            CHECK(segments[1].iov_len == 0);
        }
        delivered += total;
        return (ssize_t)total;
    }
    if (strcmp(mode, "zero") == 0) return 0;
    if (strcmp(mode, "error") == 0 || (strcmp(mode, "interrupted") == 0 && calls == 1)) {
        errno = strcmp(mode, "error") == 0 ? EIO : EINTR;
        return -1;
    }
    unsigned char joined[64];
    CHECK(total > 0 && total <= sizeof(joined));
    memcpy(joined, segments[0].iov_base, segments[0].iov_len);
    memcpy(joined + segments[0].iov_len, segments[1].iov_base, segments[1].iov_len);
    const size_t accepted = strcmp(mode, "short") == 0 ? 1 : total;
    CHECK(seen_length + accepted <= sizeof(seen));
    memcpy(seen + seen_length, joined, accepted);
    seen_length += accepted;
    return (ssize_t)accepted;
}

static int println_modes(void) {
    static const unsigned char body[] = {0xe5, 0x8c, 0x97, 0, 0xc3, 0xa9};
    static const unsigned char line[] = {0xe5, 0x8c, 0x97, 0, 0xc3, 0xa9, '\n'};
    if (strcmp(mode, "error") == 0 || strcmp(mode, "zero") == 0) {
        CHECK(println_write(body, sizeof(body)) != 0 && calls == 1);
        return 0;
    }
    if (strcmp(mode, "huge") == 0) {
        /* 仅保留虚拟地址空间而不分配物理页，保证 inbounds GEP 全程合法并校验每段偏移与末段 LF。 */
        huge_length = (size_t)INT_MAX * 2 + 7;
        void *mapped = mmap(NULL, huge_length, PROT_NONE, MAP_PRIVATE | MAP_ANON, -1, 0);
        CHECK(mapped != MAP_FAILED);
        huge_base = (const unsigned char *)mapped;
        CHECK(println_write(huge_base, huge_length) == 0 && delivered == huge_length + 1 && calls == 3);
        CHECK(munmap(mapped, huge_length) == 0);
        return 0;
    }
    if (strcmp(mode, "empty") == 0) {
        CHECK(println_write(body, 0) == 0 && calls == 1 && seen_length == 1 && seen[0] == '\n');
        return 0;
    }
    CHECK(println_write(body, sizeof(body)) == 0);
    CHECK(seen_length == sizeof(line) && memcmp(seen, line, sizeof(line)) == 0);
    CHECK(calls == (strcmp(mode, "short") == 0 ? 7 : strcmp(mode, "interrupted") == 0 ? 2 : 1));
    return 0;
}

/* abort */
#define THREADS 8
static atomic_int waiting, started, ended, late_parked;
static _Thread_local int counted, late, pauses;
static char reports[4096];
static size_t reports_length;

static void *report_thread(void *argument) {
    char message[32];
    const int length = snprintf(message, sizeof(message), "thread %d", (int)(intptr_t)argument);
    late = (int)(intptr_t)argument == THREADS;
    if ((int)(intptr_t)argument == THREADS - 1) {
        /* 不带报告的 abort 也要排队，不得截断别人的报告。等首次写出开始，保证它不是第一个号。 */
        while (!atomic_load(&started)) usleep(100);
        abort_begin();
        abort_end();
    }
    abort_report(message, (size_t)length, "  at x\n", 7);
    CHECK(!"an aborting thread returned to its caller");
    return NULL;
}

ssize_t test_write(int fd, const void *bytes, size_t length) {
    CHECK(fd == STDERR_FILENO && !late && !atomic_load(&ended));
    /* 首次写出停到其余线程都在排队，使八份报告必然同时在途。 */
    if (atomic_exchange(&started, 1) == 0 && strcmp(mode, "together") == 0) {
        while (atomic_load(&waiting) < THREADS - 1) usleep(100);
    }
    if (strcmp(mode, "unwritable") == 0) {
        errno = EPIPE;
        return -1;
    }
    /* 逐字节接受，给交错留出机会。 */
    CHECK(length > 0 && reports_length + 1 < sizeof(reports));
    reports[reports_length++] = *(const char *)bytes;
    return 1;
}

int test_poll(void *descriptors, unsigned long count, int timeout) {
    CHECK(descriptors == NULL && count == 0 && timeout > 0);
    if (!counted) {
        counted = 1;
        atomic_fetch_add(&waiting, 1);
    }
    usleep(100);
    return 0;
}

int test_pause(void) {
    /* 像被信号打断一样返回几次：停下的线程仍不得回到调用者。 */
    if (++pauses < 4) return -1;
    if (late) atomic_store(&late_parked, 1);
    for (;;) pause();
}

void test_abort(void) {
    CHECK(atomic_exchange(&ended, 1) == 0);
    if (strcmp(mode, "together") == 0) {
        for (int id = 0; id < THREADS - 1; ++id) {
            char report[64];
            snprintf(report, sizeof(report), "abort: thread %d\n  at x\n", id);
            char *found = strstr(reports, report);
            CHECK(found != NULL && strstr(found + 1, report) == NULL);
        }
        CHECK(reports_length == (THREADS - 1) * strlen("abort: thread 0\n  at x\n"));
    }
    /* 收尾之后才 abort 的线程不再开始报告（test_write 会拒绝），也不再次调用 abort。 */
    pthread_t thread;
    CHECK(pthread_create(&thread, NULL, report_thread, (void *)(intptr_t)THREADS) == 0);
    while (!atomic_load(&late_parked)) usleep(100);
    _exit(0);
}

int main(int argc, char **argv) {
    CHECK(argc == 2);
    alarm(30);
    mode = argv[1];
    if (strcmp(mode, "together") != 0 && strcmp(mode, "unwritable") != 0) return println_modes();
    pthread_t threads[THREADS];
    for (int id = 0; id < THREADS; ++id) {
        CHECK(pthread_create(&threads[id], NULL, report_thread, (void *)(intptr_t)id) == 0);
    }
    pthread_join(threads[0], NULL);
    return 1;
}
