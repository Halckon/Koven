#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <unistd.h>

/* 被测描述符：stdout helper 为 1，stderr helper 由编译参数改为 2（SPEC-0878）。 */
#ifndef KOVEN_TEST_FD
#define KOVEN_TEST_FD STDOUT_FILENO
#endif

extern int koven_test_stdout_write(const void *, size_t);

static const unsigned char payload[] = {0xe5, 0x8c, 0x97, 0, 0xc3, 0xa9};

static void redirect_broken_pipe(void) {
    int fds[2];
    assert(pipe(fds) == 0);
    assert(close(fds[0]) == 0);
    assert(dup2(fds[1], KOVEN_TEST_FD) == KOVEN_TEST_FD);
    assert(close(fds[1]) == 0);
}

static int full_nonblocking_pipe(void) {
    int fds[2];
    assert(pipe(fds) == 0);
    int flags = fcntl(fds[1], F_GETFL);
    assert(flags >= 0);
    assert(fcntl(fds[1], F_SETFL, flags | O_NONBLOCK) == 0);
    const unsigned char block[4096] = {0};
    while (write(fds[1], block, sizeof(block)) > 0) {}
    assert(errno == EAGAIN || errno == EWOULDBLOCK);
    while (write(fds[1], block, 1) > 0) {}
    assert(errno == EAGAIN || errno == EWOULDBLOCK);
    assert(dup2(fds[1], KOVEN_TEST_FD) == KOVEN_TEST_FD);
    assert(close(fds[1]) == 0);
    return fds[0];
}

static int redirect_limited_file(void) {
    char path[] = "limit.XXXXXX";
    int fd = mkstemp(path);
    assert(fd >= 0);
    assert(unlink(path) == 0);
    assert(dup2(fd, KOVEN_TEST_FD) == KOVEN_TEST_FD);
    struct rlimit cap;
    assert(getrlimit(RLIMIT_FSIZE, &cap) == 0);
    cap.rlim_cur = 2;
    assert(setrlimit(RLIMIT_FSIZE, &cap) == 0);
    return fd;
}

int main(int argc, char **argv) {
    assert(argc == 2);
    alarm(10);
    if (strcmp(argv[1], "bytes") == 0) {
        return koven_test_stdout_write(payload, sizeof(payload));
    }
    if (strcmp(argv[1], "closed") == 0) {
        assert(close(KOVEN_TEST_FD) == 0);
        assert(koven_test_stdout_write(NULL, 0) == 0);
        assert(koven_test_stdout_write(payload, sizeof(payload)) == 5); /* SPEC-1597：EBADF */
        return 0;
    }

    if (strcmp(argv[1], "nonblocking-pipe") == 0) {
        int read_end = full_nonblocking_pipe();
        const int flags = fcntl(KOVEN_TEST_FD, F_GETFL);
        assert((flags & O_NONBLOCK) != 0);
        assert(koven_test_stdout_write(payload, sizeof(payload)) == 4); /* SPEC-1597：EAGAIN */
        assert(fcntl(KOVEN_TEST_FD, F_GETFL) == flags);
        assert(close(read_end) == 0);
        return 0;
    }

    const int file = strncmp(argv[1], "limit", 5) == 0;
    const int preserve_pending = strstr(argv[1], "pending") != NULL;
    const int disposition = strstr(argv[1], "ignored") != NULL;
    const int signum = file ? SIGXFSZ : SIGPIPE;
    struct sigaction initial_action = {0};
    initial_action.sa_handler = disposition ? SIG_IGN : SIG_DFL;
    assert(sigemptyset(&initial_action.sa_mask) == 0);
    assert(sigaction(signum, &initial_action, NULL) == 0);
    const int fd = file ? redirect_limited_file() : -1;
    if (!file) {
        redirect_broken_pipe();
    }

    sigset_t extra_mask, before, after, pending;
    assert(sigemptyset(&extra_mask) == 0);
    assert(sigaddset(&extra_mask, SIGUSR1) == 0);
    if (preserve_pending) {
        assert(sigaddset(&extra_mask, signum) == 0);
    }
    assert(pthread_sigmask(SIG_BLOCK, &extra_mask, NULL) == 0);
    if (preserve_pending) {
        assert(raise(signum) == 0);
        assert(sigpending(&pending) == 0);
        assert(sigismember(&pending, signum) == 1);
    }
    assert(pthread_sigmask(SIG_SETMASK, NULL, &before) == 0);

    assert(koven_test_stdout_write(payload, sizeof(payload)) == (file ? 2 : 3));

    assert(pthread_sigmask(SIG_SETMASK, NULL, &after) == 0);
    const int signals[] = {SIGUSR1, SIGPIPE, SIGXFSZ};
    for (size_t i = 0; i < sizeof(signals) / sizeof(signals[0]); ++i) {
        assert(sigismember(&after, signals[i]) == sigismember(&before, signals[i]));
    }
    assert(sigpending(&pending) == 0);
    assert(sigismember(&pending, signum) == preserve_pending);
    struct sigaction after_action;
    assert(sigaction(signum, NULL, &after_action) == 0);
    assert(after_action.sa_handler == initial_action.sa_handler);
    if (file) {
        unsigned char actual[3];
        assert(pread(fd, actual, sizeof(actual), 0) == 2);
        assert(memcmp(actual, payload, 2) == 0);
        assert(close(fd) == 0);
    }
    return 0;
}
