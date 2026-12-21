/* SPEC-0927 close/EINTR host probe: make a real close() block and interrupt it with a signal.
 *
 * A loopback TCP client fills its send buffer towards a peer that never reads, then sets
 * SO_LINGER (SO_LINGER_SEC on Darwin, where SO_LINGER counts ticks) to 5 seconds, so close() waits
 * for the queued data and FIN that the zero window never lets out. SIGALRM is installed without
 * SA_RESTART and fires 200 ms into close(). The probe records close's return value and errno, whether
 * the handler ran, the elapsed time, and whether the descriptor is still open afterwards
 * (fcntl(F_GETFD)). Nothing is interposed: this is the host's own behaviour.
 *
 * Mode `libc` calls the host close() directly; mode `runtime` calls the real `koven.net.close` helper
 * (exported by the Rust test as `koven_test_close`), which returns 0 or a negative status code.
 * The only failures are setup failures (exit 2) and, for the runtime helper, a descriptor that is
 * still open after it returned (exit 1): the helper never retries, so it assumes the host released
 * the descriptor even when close() reports EINTR. A host whose close does not block prints
 * `blocked=no` and still succeeds.
 */
#if defined(__APPLE__)
#define _DARWIN_C_SOURCE
#else
#define _GNU_SOURCE
#endif
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

int32_t koven_test_close(int64_t fd);

static volatile sig_atomic_t alarms;

static void on_alarm(int signal_number) {
    (void)signal_number;
    alarms += 1;
}

static double now_ms(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (double)now.tv_sec * 1000.0 + (double)now.tv_nsec / 1e6;
}

static void fail(const char *what) {
    printf("setup failed: %s: %s\n", what, strerror(errno));
    exit(2);
}

static const char *host_name(void) {
#if defined(__APPLE__)
    return "macos";
#elif defined(__linux__)
    return "linux";
#else
    return "other";
#endif
}

static const char *errno_name(int code) {
    switch (code) {
    case 0: return "0";
    case EINTR: return "EINTR";
    case EBADF: return "EBADF";
    case EIO: return "EIO";
    case EWOULDBLOCK: return "EWOULDBLOCK";
#if defined(EINPROGRESS)
    case EINPROGRESS: return "EINPROGRESS";
#endif
    default: return "other";
    }
}

int main(int argc, char **argv) {
    if (argc != 2 || (strcmp(argv[1], "libc") != 0 && strcmp(argv[1], "runtime") != 0)) {
        fprintf(stderr, "usage: close-host libc|runtime\n");
        return 2;
    }
    int runtime = strcmp(argv[1], "runtime") == 0;
    alarm(30); /* backstop: the default action kills a hung probe; replaced below */

    int listener = socket(AF_INET, SOCK_STREAM, 0);
    if (listener < 0) fail("socket listener");
    int small = 4096;
    /* Accepted sockets inherit the listener's receive buffer: keep the peer's window small. */
    setsockopt(listener, SOL_SOCKET, SO_RCVBUF, &small, sizeof small);
    struct sockaddr_in address;
    memset(&address, 0, sizeof address);
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (bind(listener, (struct sockaddr *)&address, sizeof address) != 0) fail("bind");
    if (listen(listener, 1) != 0) fail("listen");
    socklen_t length = sizeof address;
    if (getsockname(listener, (struct sockaddr *)&address, &length) != 0) fail("getsockname");

    int client = socket(AF_INET, SOCK_STREAM, 0);
    if (client < 0) fail("socket client");
    setsockopt(client, SOL_SOCKET, SO_SNDBUF, &small, sizeof small);
    if (connect(client, (struct sockaddr *)&address, sizeof address) != 0) fail("connect");
    int peer = accept(listener, NULL, NULL);
    if (peer < 0) fail("accept");

    /* Fill the send buffer: write without blocking until the zero window stops the client. */
    int flags = fcntl(client, F_GETFL);
    if (fcntl(client, F_SETFL, flags | O_NONBLOCK) != 0) fail("O_NONBLOCK");
    static char chunk[16384];
    memset(chunk, 'k', sizeof chunk);
    size_t queued = 0;
    double fill_until = now_ms() + 2000.0;
    for (;;) {
        ssize_t written = write(client, chunk, sizeof chunk);
        if (written > 0) {
            queued += (size_t)written;
            continue;
        }
        if (written < 0 && errno == EINTR) continue;
        if (written < 0 && errno == EAGAIN) {
            /* The window may still be closing; stop once nothing more goes out for a while. */
            if (now_ms() > fill_until) break;
            usleep(20000);
            if (write(client, chunk, 1) == 1) {
                queued += 1;
                continue;
            }
            if (errno == EAGAIN) break;
        }
        fail("fill");
    }
    if (fcntl(client, F_SETFL, flags) != 0) fail("restore blocking");

    struct linger linger = {1, 5};
#if defined(__APPLE__)
    if (setsockopt(client, SOL_SOCKET, SO_LINGER_SEC, &linger, sizeof linger) != 0) fail("SO_LINGER_SEC");
#else
    if (setsockopt(client, SOL_SOCKET, SO_LINGER, &linger, sizeof linger) != 0) fail("SO_LINGER");
#endif

    struct sigaction action;
    memset(&action, 0, sizeof action);
    action.sa_handler = on_alarm;
    sigemptyset(&action.sa_mask);
    action.sa_flags = 0; /* no SA_RESTART */
    if (sigaction(SIGALRM, &action, NULL) != 0) fail("sigaction");
    alarm(0);
    struct itimerval timer;
    memset(&timer, 0, sizeof timer);
    timer.it_value.tv_usec = 200000;
    if (setitimer(ITIMER_REAL, &timer, NULL) != 0) fail("setitimer");

    double started = now_ms();
    errno = 0;
    int result = runtime ? (int)koven_test_close(client) : close(client);
    int error = errno;
    double elapsed = now_ms() - started;
    memset(&timer, 0, sizeof timer);
    setitimer(ITIMER_REAL, &timer, NULL);

    errno = 0;
    int state = fcntl(client, F_GETFD);
    int state_error = errno;
    int still_open = state != -1;
    printf("close-eintr: host=%s caller=%s result=%d errno=%d(%s) interrupted=%s blocked=%s "
           "elapsed_ms=%.0f fd_after=%s queued=%zu\n",
           host_name(), runtime ? "runtime" : "libc", result, result < 0 ? error : 0,
           result < 0 ? errno_name(error) : "0", alarms > 0 ? "yes" : "no",
           elapsed >= 150.0 ? "yes" : "no", elapsed,
           still_open ? "open" : (state_error == EBADF ? "closed(EBADF)" : "closed(other)"),
           queued);
    fflush(stdout);
    if (still_open) close(client);
    close(peer);
    close(listener);
    return runtime && still_open ? 1 : 0;
}
