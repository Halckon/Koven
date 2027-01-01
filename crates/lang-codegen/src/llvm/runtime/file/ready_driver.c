/* SPEC-1597：koven.stream.wait_readable 的注入驱动。 */
#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <errno.h>
#include <poll.h>
#include <stdalign.h>
#include <stdint.h>
#include <unistd.h>

int wait_readable(int fd);

static int calls;
static int interrupts;
static int fail_with;

int test_poll(struct pollfd *fds, nfds_t count, int timeout) {
    calls++;
    assert(((uintptr_t)fds) % alignof(struct pollfd) == 0);
    assert(count == 1 && timeout == -1);
    assert(fds[0].fd == 7 && fds[0].events == POLLIN && fds[0].revents == 0);
    if (interrupts > 0) {
        interrupts--;
        errno = EINTR;
        return -1;
    }
    if (fail_with != 0) {
        errno = fail_with;
        return -1;
    }
    fds[0].revents = POLLIN;
    return 1;
}

int main(void) {
    alarm(10);
    assert(wait_readable(7) == 0 && calls == 1);
    calls = 0;
    interrupts = 2;
    assert(wait_readable(7) == 0 && calls == 3);
    calls = 0;
    fail_with = EBADF;
    assert(wait_readable(7) == -18 && calls == 1);
    calls = 0;
    fail_with = ENOMEM;
    assert(wait_readable(7) == -5 && calls == 1);
    return 0;
}
