/* SPEC-1034：带时限网络 helper 的原生驱动（由 timed_tests.rs 编译并按模式运行）。
 *
 * 驱动自己定义 poll、recv、send、sendto（SPEC-1044）、recvmsg、socket 与 clock_gettime：链接时目标文件里 helper 对这些
 * 符号的引用解析到这里，计数后经 dlsym(RTLD_NEXT) 转给宿主实现，按需注入 EINTR、虚假就绪、提前返回
 * 等故障；scope 模式另截获 connect，核对带 scope 的端点字经同一 encode_endpoint 写入 sin6_scope_id
 * （SPEC-1033 合流）。每个模式成功时只打印 "ok"（个别宿主行为无法复现时打印 "skip: ..."），失败时打印原因并以
 * 1 退出。计时只断言下界（不早返回）；上界只是宽松的防挂死检查。 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

extern long long koven_test_deadline(long long timeout);
/* 端点字（SPEC-1033）：scope << 32 | family << 16 | port，为 64 位。 */
extern long long koven_test_tcp_open(long long high, long long low, long long family_port);
extern long long koven_test_tcp_connect_timed(long long high, long long low,
                                              long long family_port, long long deadline);
extern long long koven_test_accept(long long fd);
extern long long koven_test_accept_timed(long long fd, long long deadline);
extern long long koven_test_read_timed(long long fd, unsigned char *data, long long length,
                                       int start, int end, long long deadline);
extern long long koven_test_write_timed(long long fd, const unsigned char *data, long long length,
                                        int start, int end, long long deadline);
extern long long koven_test_receive_from_timed(long long fd, unsigned char *data, long long length,
                                               unsigned char *raw, long long raw_length,
                                               long long deadline);
extern long long koven_test_udp_open(long long high, long long low, long long family_port);
/* SPEC-1044：UDP 发送的带时限形态与已连接 UDP 的创建。 */
extern long long koven_test_send_to_timed(long long fd, const unsigned char *data, long long length,
                                          int start, int end, long long high, long long low,
                                          long long family_port, long long deadline);
extern long long koven_test_send_timed(long long fd, const unsigned char *data, long long length,
                                       int start, int end, long long deadline);
extern long long koven_test_udp_connect(long long high, long long low, long long family_port);
extern int koven_test_local_addr(long long fd, unsigned char *raw, long long length);
extern int koven_test_close(long long fd);

#define TIMED_OUT (-11LL)
#define REFUSED (-7LL)
#define RESET (-8LL)
#define INVALID (-1LL)
#define UNSUPPORTED (-5LL)
#define OTHER (-6LL)
#define DATAGRAM_TOO_LARGE (-10LL)
#define MS 1000000LL
#define LOOPBACK 0x7f000001LL

static int calls_poll, calls_recv, calls_send, calls_recvmsg, calls_socket, calls_clock;
static int calls_sendto;
static int poll_args[64];
static int inject_poll_ready, inject_poll_zero, inject_poll_eintr_half;
/* SPEC-1044：UDP 描述符在回环上几乎总是可写；置位后 poll 只按时限睡眠、报告未就绪（模拟不可写）。 */
static int poll_never_ready;
static int recv_would_block;
static int sends_timed, sends_timed_blocking, inject_send_errno;
static int calls_close, inject_close_eintr;

/* 模拟在实际关闭之前被中断，只有第一次调用返回 EINTR。重试会真的关掉描述符。 */
int koven_test_host_close(int fd) {
    calls_close++;
    if (inject_close_eintr && calls_close == 1) {
        errno = EINTR;
        return -1;
    }
    return close(fd);
}

static void *next_symbol(const char *name) {
    void *symbol = dlsym(RTLD_NEXT, name);
    if (symbol == NULL) {
        fprintf(stderr, "missing host symbol %s\n", name);
        _exit(2);
    }
    return symbol;
}

static void reset_counts(void) {
    calls_poll = calls_recv = calls_send = calls_recvmsg = calls_socket = calls_clock = 0;
    calls_sendto = 0;
    recv_would_block = 0;
    sends_timed = sends_timed_blocking = 0;
    memset(poll_args, 0, sizeof poll_args);
}

int poll(struct pollfd *fds, nfds_t count, int timeout) {
    static int (*real)(struct pollfd *, nfds_t, int);
    if (real == NULL) real = (int (*)(struct pollfd *, nfds_t, int))next_symbol("poll");
    if (calls_poll < 64) poll_args[calls_poll] = timeout;
    calls_poll++;
    if (inject_poll_ready > 0) {
        inject_poll_ready--;
        fds[0].revents = fds[0].events;
        return 1;
    }
    if (inject_poll_zero > 0) {
        inject_poll_zero--;
        return 0;
    }
    if (inject_poll_eintr_half > 0) {
        inject_poll_eintr_half--;
        if (poll_never_ready)
            real(NULL, 0, timeout < 0 ? 100 : timeout / 2);
        else
            real(fds, count, timeout < 0 ? 100 : timeout / 2);
        errno = EINTR;
        return -1;
    }
    if (poll_never_ready) {
        real(NULL, 0, timeout);
        fds[0].revents = 0;
        return 0;
    }
    return real(fds, count, timeout);
}

ssize_t recv(int fd, void *data, size_t length, int flags) {
    static ssize_t (*real)(int, void *, size_t, int);
    if (real == NULL) real = (ssize_t (*)(int, void *, size_t, int))next_symbol("recv");
    calls_recv++;
    ssize_t result = real(fd, data, length, flags);
    if (result < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) recv_would_block++;
    return result;
}

/* 带时限的 send（带 MSG_DONTWAIT）必须在 O_NONBLOCK 的描述符上发出：XNU 的 send 不理会
 * MSG_DONTWAIT，阻塞描述符上的大 send 会一直等到全部入队（SPEC-1034 §3.2）。Linux 上同样核对，
 * 让这条合同在两宿主都有测试。inject_send_errno 让下一次 send 不进宿主、直接以该 errno 失败。 */
ssize_t send(int fd, const void *data, size_t length, int flags) {
    static ssize_t (*real)(int, const void *, size_t, int);
    if (real == NULL) real = (ssize_t (*)(int, const void *, size_t, int))next_symbol("send");
    calls_send++;
    if (flags & MSG_DONTWAIT) {
        sends_timed++;
        if ((fcntl(fd, F_GETFL) & O_NONBLOCK) == 0) sends_timed_blocking++;
    }
    if (inject_send_errno != 0) {
        errno = inject_send_errno;
        inject_send_errno = 0;
        return -1;
    }
    return real(fd, data, length, flags);
}

/* SPEC-1044：同 send 的计数与注入；带时限的 sendto 也必须在 O_NONBLOCK 的描述符上发出。 */
ssize_t sendto(int fd, const void *data, size_t length, int flags, const struct sockaddr *address,
               socklen_t address_length) {
    static ssize_t (*real)(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
    if (real == NULL)
        real = (ssize_t (*)(int, const void *, size_t, int, const struct sockaddr *,
                            socklen_t))next_symbol("sendto");
    calls_sendto++;
    if (flags & MSG_DONTWAIT) {
        sends_timed++;
        if ((fcntl(fd, F_GETFL) & O_NONBLOCK) == 0) sends_timed_blocking++;
    }
    if (inject_send_errno != 0) {
        errno = inject_send_errno;
        inject_send_errno = 0;
        return -1;
    }
    return real(fd, data, length, flags, address, address_length);
}

ssize_t recvmsg(int fd, struct msghdr *message, int flags) {
    static ssize_t (*real)(int, struct msghdr *, int);
    if (real == NULL) real = (ssize_t (*)(int, struct msghdr *, int))next_symbol("recvmsg");
    calls_recvmsg++;
    return real(fd, message, flags);
}

/* scope 模式：宿主可能没有 IPv6，AF_INET6 的 socket 换成 AF_INET 描述符；connect 只记录地址并报
 * ECONNREFUSED，不触碰网络。 */
static int fake_inet6;
static struct sockaddr_in6 captured;
static socklen_t captured_length;
static int calls_connect;

int socket(int domain, int type, int protocol) {
    static int (*real)(int, int, int);
    if (real == NULL) real = (int (*)(int, int, int))next_symbol("socket");
    calls_socket++;
    if (fake_inet6 && domain == AF_INET6) domain = AF_INET;
    return real(domain, type, protocol);
}

int connect(int fd, const struct sockaddr *address, socklen_t length) {
    static int (*real)(int, const struct sockaddr *, socklen_t);
    if (real == NULL)
        real = (int (*)(int, const struct sockaddr *, socklen_t))next_symbol("connect");
    calls_connect++;
    if (!fake_inet6) return real(fd, address, length);
    memset(&captured, 0, sizeof captured);
    captured_length = length;
    memcpy(&captured, address, length < sizeof captured ? length : sizeof captured);
    errno = ECONNREFUSED;
    return -1;
}

static int (*real_clock)(clockid_t, struct timespec *);

int clock_gettime(clockid_t clock, struct timespec *spec) {
    if (real_clock == NULL)
        real_clock = (int (*)(clockid_t, struct timespec *))next_symbol("clock_gettime");
    calls_clock++;
    return real_clock(clock, spec);
}

static long long now_ns(void) {
    struct timespec spec;
    if (real_clock == NULL)
        real_clock = (int (*)(clockid_t, struct timespec *))next_symbol("clock_gettime");
    real_clock(CLOCK_MONOTONIC, &spec);
    return (long long)spec.tv_sec * 1000000000LL + spec.tv_nsec;
}

#define CHECK(condition, ...)                                                   \
    do {                                                                        \
        if (!(condition)) {                                                     \
            fprintf(stderr, "%s:%d: %s: ", __FILE__, __LINE__, #condition);      \
            fprintf(stderr, __VA_ARGS__);                                       \
            fprintf(stderr, "\n");                                              \
            exit(1);                                                            \
        }                                                                       \
    } while (0)

static long long family_port(int port) { return (4LL << 16) | port; }

static int port_of(int fd) {
    struct sockaddr_in address;
    socklen_t length = sizeof address;
    CHECK(getsockname(fd, (struct sockaddr *)&address, &length) == 0, "getsockname");
    return ntohs(address.sin_port);
}

static int lowest_free_descriptor(void) {
    int fd = open("/dev/null", O_RDONLY);
    close(fd);
    return fd;
}

static int is_nonblocking(int fd) { return (fcntl(fd, F_GETFL) & O_NONBLOCK) != 0; }

static int plain_connect(int port) {
    struct sockaddr_in address = {0};
    address.sin_family = AF_INET;
    address.sin_port = htons(port);
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    CHECK(fd >= 0, "socket");
    CHECK(connect(fd, (struct sockaddr *)&address, sizeof address) == 0, "connect %d", errno);
    return fd;
}

/* 监听器（经 helper 创建，非阻塞）与一对已连接流。 */
struct pair {
    int listener, client, server;
};

static struct pair connected_pair(void) {
    struct pair pair;
    long long listener = koven_test_tcp_open(0, LOOPBACK, family_port(0));
    CHECK(listener >= 0, "tcp_open %lld", listener);
    pair.listener = (int)listener;
    pair.client = plain_connect(port_of(pair.listener));
    long long server = koven_test_accept(listener);
    CHECK(server >= 0, "accept %lld", server);
    pair.server = (int)server;
    return pair;
}

static long long deadline_ms(long long ms) { return koven_test_deadline(ms * MS); }

static void deadline_mode(void) {
    long long before = now_ns();
    long long now = koven_test_deadline(0);
    long long after = now_ns();
    CHECK(before <= now && now <= after, "%lld %lld %lld", before, now, after);
    long long negative = koven_test_deadline(-5 * MS);
    CHECK(negative >= now && negative <= now_ns(), "negative timeout must mean now: %lld", negative);
    CHECK(koven_test_deadline(INT64_MAX) == INT64_MAX, "saturation");
    before = now_ns();
    long long second = koven_test_deadline(1000 * MS);
    after = now_ns();
    CHECK(second >= before + 1000 * MS && second <= after + 1000 * MS, "one second ahead");
}

static void *delayed_connect(void *argument) {
    int port = *(int *)argument;
    usleep(200 * 1000);
    int fd = plain_connect(port);
    usleep(100 * 1000);
    close(fd);
    return NULL;
}

static void listener_mode(void) {
    long long listener = koven_test_tcp_open(0, LOOPBACK, family_port(0));
    CHECK(listener >= 0, "tcp_open %lld", listener);
    CHECK(is_nonblocking((int)listener), "listener must be non-blocking");
    /* 无时限 accept 仍然阻塞到连接到达。 */
    int port = port_of((int)listener);
    pthread_t thread;
    pthread_create(&thread, NULL, delayed_connect, &port);
    long long start = now_ns();
    long long accepted = koven_test_accept(listener);
    long long elapsed = now_ns() - start;
    pthread_join(thread, NULL);
    CHECK(accepted >= 0, "accept %lld", accepted);
    CHECK(elapsed >= 150 * MS, "untimed accept returned early: %lld", elapsed);
    CHECK(!is_nonblocking((int)accepted), "accepted stream must be blocking");
    /* 虚假就绪：poll 报告可读但没有连接，accept 得 EAGAIN 后回到等待，直到连接真正到达。 */
    reset_counts();
    inject_poll_ready = 1;
    pthread_create(&thread, NULL, delayed_connect, &port);
    start = now_ns();
    long long second = koven_test_accept(listener);
    elapsed = now_ns() - start;
    pthread_join(thread, NULL);
    CHECK(second >= 0, "accept after spurious readiness %lld", second);
    CHECK(elapsed >= 150 * MS && calls_poll >= 2, "elapsed %lld poll=%d", elapsed, calls_poll);
    koven_test_close(second);
    koven_test_close(accepted);
    koven_test_close(listener);
}

static void close_mode(int interrupt) {
    long long listener = koven_test_tcp_open(0, LOOPBACK, family_port(0));
    CHECK(listener >= 0, "tcp_open %lld", listener);
    calls_close = 0;
    inject_close_eintr = interrupt;
    int status = koven_test_close(listener);
    CHECK(calls_close == 1, "close calls=%d", calls_close);
    if (interrupt) {
        CHECK(status == OTHER, "close EINTR status=%d", status);
        CHECK(fcntl((int)listener, F_GETFD) >= 0, "injected close must leave fd open");
        CHECK(close((int)listener) == 0, "driver cleanup");
    } else {
        CHECK(status == 0, "close status=%d", status);
        CHECK(fcntl((int)listener, F_GETFD) == -1 && errno == EBADF, "fd still open");
    }
}

static void accept_mode(void) {
    long long listener = koven_test_tcp_open(0, LOOPBACK, family_port(0));
    CHECK(listener >= 0, "tcp_open %lld", listener);
    long long start = now_ns();
    long long result = koven_test_accept_timed(listener, deadline_ms(300));
    long long elapsed = now_ns() - start;
    CHECK(result == TIMED_OUT, "expected timeout, got %lld", result);
    CHECK(elapsed >= 300 * MS && elapsed < 10000 * MS, "elapsed %lld", elapsed);
    /* 截止时间已过：不 poll、不 accept，排队的连接留给下一次 accept。 */
    int client = plain_connect(port_of((int)listener));
    reset_counts();
    result = koven_test_accept_timed(listener, koven_test_deadline(0));
    CHECK(result == TIMED_OUT && calls_poll == 0, "%lld poll=%d", result, calls_poll);
    result = koven_test_accept_timed(listener, deadline_ms(5000));
    CHECK(result >= 0, "queued connection %lld", result);
    CHECK(!is_nonblocking((int)result), "accepted stream must be blocking");
    close(client);
    koven_test_close(result);
    koven_test_close(listener);
}

static void read_mode(void) {
    struct pair pair = connected_pair();
    unsigned char buffer[16];
    memset(buffer, 0xAA, sizeof buffer);
    long long start = now_ns();
    long long result = koven_test_read_timed(pair.server, buffer, 16, 0, 16, deadline_ms(300));
    long long elapsed = now_ns() - start;
    CHECK(result == TIMED_OUT, "expected timeout, got %lld", result);
    CHECK(elapsed >= 300 * MS && elapsed < 10000 * MS, "elapsed %lld", elapsed);
    for (int i = 0; i < 16; ++i) CHECK(buffer[i] == 0xAA, "buffer[%d] changed", i);
    CHECK(!is_nonblocking(pair.server), "stream must stay blocking");
    /* 截止时间已过：一次 poll/recv 都不做，已有数据留给下一次读取。 */
    CHECK(write(pair.client, "abc", 3) == 3, "client write");
    usleep(50 * 1000);
    reset_counts();
    result = koven_test_read_timed(pair.server, buffer, 16, 0, 16, koven_test_deadline(0));
    CHECK(result == TIMED_OUT && calls_poll == 0 && calls_recv == 0, "%lld poll=%d recv=%d",
          result, calls_poll, calls_recv);
    result = koven_test_read_timed(pair.server, buffer, 16, 0, 16, deadline_ms(5000));
    CHECK(result == 3 && memcmp(buffer, "abc", 3) == 0 && buffer[3] == 0xAA, "read %lld", result);
    /* 区间：只写 buffer[5, 8)。 */
    CHECK(write(pair.client, "xyz", 3) == 3, "client write");
    result = koven_test_read_timed(pair.server, buffer, 16, 5, 8, deadline_ms(5000));
    CHECK(result == 3 && memcmp(buffer + 5, "xyz", 3) == 0 && buffer[4] == 0xAA &&
              buffer[8] == 0xAA,
          "range read %lld", result);
    /* 空区间与越界：不读时钟、不调用宿主。 */
    reset_counts();
    CHECK(koven_test_read_timed(pair.server, buffer, 16, 4, 4, 0) == 0, "empty range");
    CHECK(koven_test_read_timed(pair.server, buffer, 16, 5, 3, 0) == INVALID, "bad range");
    CHECK(koven_test_read_timed(pair.server, buffer, 16, 0, 17, 0) == INVALID, "bad range");
    CHECK(calls_clock == 0 && calls_poll == 0 && calls_recv == 0, "host touched");
    close(pair.client);
    koven_test_close(pair.server);
    koven_test_close(pair.listener);
}

static void read_faults_mode(void) {
    struct pair pair = connected_pair();
    unsigned char buffer[8];
    /* EINTR：第二次 poll 只等剩余时间，而不是重新等满时限。 */
    reset_counts();
    inject_poll_eintr_half = 1;
    long long start = now_ns();
    long long result = koven_test_read_timed(pair.server, buffer, 8, 0, 8, deadline_ms(400));
    long long elapsed = now_ns() - start;
    CHECK(result == TIMED_OUT && elapsed >= 400 * MS, "%lld after %lld", result, elapsed);
    CHECK(calls_poll >= 2, "poll calls %d", calls_poll);
    CHECK(poll_args[0] >= 390 && poll_args[0] <= 401, "first poll %d", poll_args[0]);
    CHECK(poll_args[1] <= poll_args[0] * 3 / 4, "second poll %d after EINTR", poll_args[1]);
    /* poll 提前返回 0：重读时钟继续等，不提前报告超时。 */
    reset_counts();
    inject_poll_zero = 1;
    start = now_ns();
    result = koven_test_read_timed(pair.server, buffer, 8, 0, 8, deadline_ms(300));
    elapsed = now_ns() - start;
    CHECK(result == TIMED_OUT && elapsed >= 300 * MS, "%lld after %lld", result, elapsed);
    CHECK(calls_poll >= 2, "poll calls %d", calls_poll);
    /* 虚假就绪：MSG_DONTWAIT 的 recv 得 EAGAIN，回到等待直到截止时间。 */
    reset_counts();
    inject_poll_ready = 1;
    start = now_ns();
    result = koven_test_read_timed(pair.server, buffer, 8, 0, 8, deadline_ms(300));
    elapsed = now_ns() - start;
    CHECK(result == TIMED_OUT && elapsed >= 300 * MS, "%lld after %lld", result, elapsed);
    CHECK(recv_would_block == 1, "recv EAGAIN count %d", recv_would_block);
    /* 很长的时限：单次 poll 截到 INT_MAX 毫秒，由循环分段等待。 */
    CHECK(write(pair.client, "q", 1) == 1, "client write");
    reset_counts();
    result = koven_test_read_timed(pair.server, buffer, 8, 0, 8,
                                   koven_test_deadline(40LL * 24 * 3600 * 1000 * MS));
    CHECK(result == 1 && buffer[0] == 'q', "long read %lld", result);
    CHECK(poll_args[0] == 2147483647, "poll argument %d", poll_args[0]);
    close(pair.client);
    koven_test_close(pair.server);
    koven_test_close(pair.listener);
}

static void write_mode(void) {
    struct pair pair = connected_pair();
    int small = 4096;
    setsockopt(pair.client, SOL_SOCKET, SO_RCVBUF, &small, sizeof small);
    setsockopt(pair.server, SOL_SOCKET, SO_SNDBUF, &small, sizeof small);
    enum { SIZE = 1 << 20 };
    static unsigned char bytes[SIZE];
    memset(bytes, 'w', SIZE);
    /* 有进度即返回计数（短写）；宿主 send 在 O_NONBLOCK 下发出，返回后描述符恢复阻塞。 */
    reset_counts();
    long long sent = koven_test_write_timed(pair.server, bytes, SIZE, 0, SIZE, deadline_ms(5000));
    CHECK(sent > 0 && sent < SIZE, "first write %lld", sent);
    CHECK(sends_timed >= 1 && sends_timed_blocking == 0, "timed=%d blocking=%d", sends_timed,
          sends_timed_blocking);
    CHECK(!is_nonblocking(pair.server), "stream must stay blocking after progress");
    long long total = sent;
    /* 对端不读：直到某一次在时限内毫无进度，返回 -11。 */
    long long result = 0;
    long long elapsed = 0;
    for (int round = 0; round < 1000; ++round) {
        long long start = now_ns();
        result = koven_test_write_timed(pair.server, bytes, SIZE, 0, SIZE, deadline_ms(300));
        elapsed = now_ns() - start;
        if (result < 0) break;
        total += result;
    }
    CHECK(result == TIMED_OUT, "expected timeout, got %lld", result);
    CHECK(elapsed >= 300 * MS && elapsed < 10000 * MS, "elapsed %lld", elapsed);
    CHECK(!is_nonblocking(pair.server), "stream must stay blocking");
    /* 虚假就绪：send 得 EAGAIN，恢复阻塞标志后回到等待直到截止时间。 */
    reset_counts();
    inject_poll_ready = 1;
    inject_send_errno = EAGAIN;
    long long start = now_ns();
    result = koven_test_write_timed(pair.server, bytes, SIZE, 0, SIZE, deadline_ms(300));
    elapsed = now_ns() - start;
    CHECK(result == TIMED_OUT && elapsed >= 300 * MS, "%lld after %lld", result, elapsed);
    CHECK(calls_send == 1 && sends_timed == 1, "send=%d timed=%d", calls_send, sends_timed);
    CHECK(sends_timed_blocking == 0, "timed send on a blocking descriptor");
    CHECK(!is_nonblocking(pair.server), "stream must stay blocking after EAGAIN");
    /* 宿主错误：按现有表分类（ECONNRESET 为 ConnectionReset），同样恢复阻塞标志。 */
    reset_counts();
    inject_poll_ready = 1;
    inject_send_errno = ECONNRESET;
    result = koven_test_write_timed(pair.server, bytes, SIZE, 0, SIZE, deadline_ms(5000));
    CHECK(result == RESET, "expected ConnectionReset, got %lld", result);
    CHECK(sends_timed == 1 && sends_timed_blocking == 0, "timed=%d blocking=%d", sends_timed,
          sends_timed_blocking);
    CHECK(!is_nonblocking(pair.server), "stream must stay blocking after an error");
    /* 截止时间已过与空区间：不调用宿主。 */
    reset_counts();
    CHECK(koven_test_write_timed(pair.server, bytes, SIZE, 0, SIZE, koven_test_deadline(0)) ==
              TIMED_OUT,
          "expired write");
    CHECK(calls_poll == 0 && calls_send == 0, "poll=%d send=%d", calls_poll, calls_send);
    reset_counts();
    CHECK(koven_test_write_timed(pair.server, bytes, SIZE, 9, 9, 0) == 0, "empty range");
    CHECK(koven_test_write_timed(pair.server, bytes, SIZE, 0, SIZE + 1, 0) == INVALID, "range");
    CHECK(calls_clock == 0 && calls_poll == 0 && calls_send == 0, "host touched");
    /* 对端读空后流照常可用：收到的字节数等于成功计数之和。 */
    static unsigned char sink[SIZE];
    long long received = 0;
    int flags = fcntl(pair.client, F_GETFL);
    fcntl(pair.client, F_SETFL, flags | O_NONBLOCK);
    for (;;) {
        ssize_t n = read(pair.client, sink, SIZE);
        if (n > 0) {
            received += n;
            continue;
        }
        if (n < 0 && errno == EAGAIN && received < total) {
            usleep(10 * 1000);
            continue;
        }
        break;
    }
    CHECK(received == total, "received %lld of %lld", received, total);
    result = koven_test_write_timed(pair.server, bytes, SIZE, 0, 100, deadline_ms(5000));
    CHECK(result == 100, "write after drain %lld", result);
    close(pair.client);
    koven_test_close(pair.server);
    koven_test_close(pair.listener);
}

static void connect_mode(void) {
    long long listener = koven_test_tcp_open(0, LOOPBACK, family_port(0));
    CHECK(listener >= 0, "tcp_open %lld", listener);
    int port = port_of((int)listener);
    long long stream =
        koven_test_tcp_connect_timed(0, LOOPBACK, family_port(port), deadline_ms(5000));
    CHECK(stream >= 0, "connect %lld", stream);
    CHECK(!is_nonblocking((int)stream), "connected stream must be blocking");
    long long server = koven_test_accept(listener);
    CHECK(server >= 0, "accept %lld", server);
    CHECK(write((int)stream, "hi", 2) == 2, "stream write");
    char text[2];
    CHECK(read((int)server, text, 2) == 2 && memcmp(text, "hi", 2) == 0, "round trip");
    koven_test_close(server);
    koven_test_close(stream);
    koven_test_close(listener);
    /* 已关闭的端口：EINPROGRESS 后 SO_ERROR 为 ECONNREFUSED；描述符不泄漏。 */
    int watermark = lowest_free_descriptor();
    long long refused =
        koven_test_tcp_connect_timed(0, LOOPBACK, family_port(port), deadline_ms(5000));
    CHECK(refused == REFUSED, "expected ConnectionRefused, got %lld", refused);
    CHECK(lowest_free_descriptor() == watermark, "descriptor leaked");
    /* 截止时间已过：不创建 socket。 */
    reset_counts();
    long long expired =
        koven_test_tcp_connect_timed(0, LOOPBACK, family_port(port), koven_test_deadline(0));
    CHECK(expired == TIMED_OUT && calls_socket == 0 && calls_poll == 0, "%lld socket=%d", expired,
          calls_socket);
}

/* 非阻塞地连 127.0.0.1:port，300 ms 内仍未连上（也未被拒绝）即视为挂起；客户端留在 fds 中。 */
static int connect_hangs(int port, int *fds, int *count) {
    struct sockaddr_in address = {0};
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    address.sin_port = htons(port);
    int client = socket(AF_INET, SOCK_STREAM, 0);
    fcntl(client, F_SETFL, O_NONBLOCK);
    fds[(*count)++] = client;
    if (connect(client, (struct sockaddr *)&address, sizeof address) == 0) return 0;
    struct pollfd wait = {client, POLLOUT, 0};
    return poll(&wait, 1, 300) == 0;
}

/* 返回会挂起 connect 的回环端口，打开的描述符留在 fds 中；造不出时返回 -1。设了
 * KOVEN_STALLED_CONNECT_PORT 时用宿主防火墙丢 SYN 的该端口（macOS CI 用 pf），探测不挂起即失败；
 * 否则用 backlog 填满的监听器（Linux 丢弃 SYN；macOS 不挂起）。 */
static int stalled_port(int *fds, int *count) {
    *count = 0;
    const char *configured = getenv("KOVEN_STALLED_CONNECT_PORT");
    if (configured != NULL && configured[0] != '\0') {
        int port = atoi(configured);
        CHECK(port > 0 && port < 65536, "KOVEN_STALLED_CONNECT_PORT=%s", configured);
        CHECK(connect_hangs(port, fds, count),
              "KOVEN_STALLED_CONNECT_PORT=%d does not stall connect", port);
        return port;
    }
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    fds[(*count)++] = fd;
    struct sockaddr_in address = {0};
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    CHECK(bind(fd, (struct sockaddr *)&address, sizeof address) == 0, "bind");
    CHECK(listen(fd, 0) == 0, "listen");
    int port = port_of(fd);
    for (int i = 0; i < 16; ++i) {
        if (connect_hangs(port, fds, count)) return port;
    }
    return -1;
}

static void connect_timeout_mode(void) {
    int fds[17];
    int count = 0;
    int port = stalled_port(fds, &count);
    if (port < 0) {
#ifdef __linux__
        CHECK(0, "a full backlog must drop SYNs on Linux");
#else
        printf("skip: a full backlog does not stall connect on this host\n");
        exit(0);
#endif
    }
    int watermark = lowest_free_descriptor();
    long long start = now_ns();
    long long result =
        koven_test_tcp_connect_timed(0, LOOPBACK, family_port(port), deadline_ms(300));
    long long elapsed = now_ns() - start;
    CHECK(result == TIMED_OUT, "expected timeout, got %lld", result);
    CHECK(elapsed >= 300 * MS && elapsed < 10000 * MS, "elapsed %lld", elapsed);
    CHECK(lowest_free_descriptor() == watermark, "descriptor leaked after timeout");
    for (int round = 0; round < 20; ++round) {
        result = koven_test_tcp_connect_timed(0, LOOPBACK, family_port(port), deadline_ms(10));
        CHECK(result == TIMED_OUT, "round %d: %lld", round, result);
    }
    CHECK(lowest_free_descriptor() == watermark, "descriptor leaked after 20 timeouts");
    for (int i = 0; i < count; ++i) close(fds[i]);
}

/* SPEC-1033 合流：带时限的 connect 与无时限形态共用 encode_endpoint；scope 写入 sin6_scope_id，IPv4 带
 * scope 为 InvalidInput 且不创建 socket；截止时间已过同样不创建 socket。 */
static void scope_mode(void) {
    fake_inet6 = 1;
    long long high = (long long)0xfe80ULL << 48;
    long long word = (7LL << 32) | (6LL << 16) | 4243;
    int watermark = lowest_free_descriptor();
    reset_counts();
    calls_connect = 0;
    long long result = koven_test_tcp_connect_timed(high, 0xabLL, word, deadline_ms(5000));
    CHECK(result == REFUSED, "expected ConnectionRefused, got %lld", result);
    CHECK(calls_socket == 1 && calls_connect == 1, "socket=%d connect=%d", calls_socket,
          calls_connect);
    CHECK(captured_length == sizeof(struct sockaddr_in6), "length %u", (unsigned)captured_length);
    CHECK(captured.sin6_family == AF_INET6, "family %d", captured.sin6_family);
    CHECK(ntohs(captured.sin6_port) == 4243, "port %d", ntohs(captured.sin6_port));
    CHECK(captured.sin6_scope_id == 7, "scope %u", captured.sin6_scope_id);
    CHECK(captured.sin6_flowinfo == 0, "flowinfo %u", captured.sin6_flowinfo);
    static const unsigned char expected[16] = {0xfe, 0x80, 0, 0, 0, 0, 0, 0,
                                               0,    0,    0, 0, 0, 0, 0, 0xab};
    CHECK(memcmp(&captured.sin6_addr, expected, 16) == 0, "address bytes");
    CHECK(lowest_free_descriptor() == watermark, "descriptor leaked");
    /* 最大 scope 也按 32 位无符号原样写出。 */
    word = (0xffffffffLL << 32) | (6LL << 16) | 1;
    result = koven_test_tcp_connect_timed(high, 0xabLL, word, deadline_ms(5000));
    CHECK(result == REFUSED && captured.sin6_scope_id == 0xffffffffu, "%lld scope %u", result,
          captured.sin6_scope_id);
    /* IPv4 带 scope：InvalidInput，不创建 socket、不读时钟以外的宿主。 */
    reset_counts();
    calls_connect = 0;
    result = koven_test_tcp_connect_timed(0, LOOPBACK, (7LL << 32) | family_port(1),
                                          deadline_ms(5000));
    CHECK(result == INVALID && calls_socket == 0 && calls_connect == 0, "%lld", result);
    /* 截止时间已过：带 scope 也不创建 socket。 */
    reset_counts();
    calls_connect = 0;
    result = koven_test_tcp_connect_timed(high, 0xabLL, (7LL << 32) | (6LL << 16) | 1,
                                          koven_test_deadline(0));
    CHECK(result == TIMED_OUT && calls_socket == 0 && calls_connect == 0, "%lld", result);
    fake_inet6 = 0;
}

static void udp_mode(void) {
    long long fd = koven_test_udp_open(0, LOOPBACK, family_port(0));
    CHECK(fd >= 0, "udp_open %lld", fd);
    /* 地址数组布局同无时限 receive_from（SPEC-1033）：raw[0..23) 为端点（含 scope），raw[23] 为截断。 */
    unsigned char buffer[8], raw[24];
    memset(buffer, 0xAA, sizeof buffer);
    memset(raw, 0xBB, sizeof raw);
    long long start = now_ns();
    long long result = koven_test_receive_from_timed(fd, buffer, 8, raw, 24, deadline_ms(300));
    long long elapsed = now_ns() - start;
    CHECK(result == TIMED_OUT, "expected timeout, got %lld", result);
    CHECK(elapsed >= 300 * MS && elapsed < 10000 * MS, "elapsed %lld", elapsed);
    for (int i = 0; i < 8; ++i) CHECK(buffer[i] == 0xAA, "buffer[%d] changed", i);
    for (int i = 0; i < 24; ++i) CHECK(raw[i] == 0xBB, "raw[%d] changed", i);
    /* 报文已排队但截止时间已过：不调用宿主，报文留在队列里。 */
    int sender = socket(AF_INET, SOCK_DGRAM, 0);
    struct sockaddr_in address = {0};
    address.sin_family = AF_INET;
    address.sin_port = htons(port_of((int)fd));
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    CHECK(sendto(sender, "dgram", 5, 0, (struct sockaddr *)&address, sizeof address) == 5,
          "sendto");
    usleep(50 * 1000);
    reset_counts();
    result = koven_test_receive_from_timed(fd, buffer, 8, raw, 24, koven_test_deadline(0));
    CHECK(result == TIMED_OUT && calls_poll == 0 && calls_recvmsg == 0, "%lld", result);
    /* 短于 24 字节的地址数组：InvalidInput，不调用宿主、报文留在队列里。 */
    reset_counts();
    result = koven_test_receive_from_timed(fd, buffer, 8, raw, 23, deadline_ms(5000));
    CHECK(result == INVALID && calls_poll == 0 && calls_recvmsg == 0, "short raw %lld", result);
    result = koven_test_receive_from_timed(fd, buffer, 8, raw, 24, deadline_ms(5000));
    CHECK(result == 5 && memcmp(buffer, "dgram", 5) == 0 && raw[0] == 4, "receive %lld", result);
    for (int i = 19; i < 24; ++i) CHECK(raw[i] == 0, "scope/trunc raw[%d] = %d", i, raw[i]);
    /* 空数组：不读时钟、不调用宿主。 */
    reset_counts();
    CHECK(koven_test_receive_from_timed(fd, buffer, 0, raw, 24, 0) == INVALID, "empty buffer");
    CHECK(calls_clock == 0 && calls_poll == 0 && calls_recvmsg == 0, "host touched");
    close(sender);
    koven_test_close(fd);
}

/* SPEC-1044：不阻塞地取走一个排队的数据报；没有报文返回 -1。 */
static long long drain_one(int fd, unsigned char *buffer, size_t size) {
    return recv(fd, buffer, size, MSG_DONTWAIT);
}

/* 回环上的普通 UDP 接收端（不经 helper，计数不受影响以外不注入）。 */
static int plain_receiver(void) {
    int fd = socket(AF_INET, SOCK_DGRAM, 0);
    CHECK(fd >= 0, "receiver socket");
    struct sockaddr_in address = {0};
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    CHECK(bind(fd, (struct sockaddr *)&address, sizeof address) == 0, "receiver bind");
    return fd;
}

/* 两种带时限 UDP 发送共用的故障场景；send_one(deadline) 发出 bytes[1, 4)（"abc"）。 */
typedef long long (*timed_send)(long long fd, int receiver_port, int start, int end,
                                long long deadline);

static const unsigned char payload[6] = {'x', 'a', 'b', 'c', 'y', 'z'};

static void check_udp_send_faults(long long fd, int receiver, int port, timed_send send_one,
                                  int *host_calls) {
    unsigned char buffer[16];
    /* 正常发送：对端恰好收到区间内的一个数据报；发送时描述符为 O_NONBLOCK，返回后恢复阻塞。 */
    reset_counts();
    long long result = send_one(fd, port, 1, 4, deadline_ms(5000));
    CHECK(result == 3, "send %lld", result);
    CHECK(sends_timed == 1 && sends_timed_blocking == 0, "timed=%d blocking=%d", sends_timed,
          sends_timed_blocking);
    CHECK(!is_nonblocking((int)fd), "socket must stay blocking");
    usleep(20 * 1000);
    CHECK(drain_one(receiver, buffer, sizeof buffer) == 3 && memcmp(buffer, "abc", 3) == 0,
          "peer datagram");
    CHECK(drain_one(receiver, buffer, sizeof buffer) < 0, "exactly one datagram");
    /* 一直不可写：到期返回 -11，不早返回，宿主一次发送都没有，对端什么也收不到。 */
    reset_counts();
    poll_never_ready = 1;
    long long start = now_ns();
    result = send_one(fd, port, 1, 4, deadline_ms(300));
    long long elapsed = now_ns() - start;
    CHECK(result == TIMED_OUT, "expected timeout, got %lld", result);
    CHECK(elapsed >= 300 * MS && elapsed < 10000 * MS, "elapsed %lld", elapsed);
    CHECK(*host_calls == 0 && calls_poll >= 1, "send=%d poll=%d", *host_calls, calls_poll);
    /* EINTR：第二次 poll 只等剩余时间。 */
    reset_counts();
    inject_poll_eintr_half = 1;
    start = now_ns();
    result = send_one(fd, port, 1, 4, deadline_ms(400));
    elapsed = now_ns() - start;
    CHECK(result == TIMED_OUT && elapsed >= 400 * MS, "%lld after %lld", result, elapsed);
    CHECK(calls_poll >= 2, "poll calls %d", calls_poll);
    CHECK(poll_args[0] >= 390 && poll_args[0] <= 401, "first poll %d", poll_args[0]);
    CHECK(poll_args[1] <= poll_args[0] * 3 / 4, "second poll %d after EINTR", poll_args[1]);
    CHECK(*host_calls == 0, "send=%d", *host_calls);
    /* 虚假就绪：发送得 EAGAIN，恢复阻塞标志后回到等待，按原截止时间到期。 */
    reset_counts();
    inject_poll_ready = 1;
    inject_send_errno = EAGAIN;
    start = now_ns();
    result = send_one(fd, port, 1, 4, deadline_ms(300));
    elapsed = now_ns() - start;
    CHECK(result == TIMED_OUT && elapsed >= 300 * MS && elapsed < 10000 * MS, "%lld after %lld",
          result, elapsed);
    CHECK(*host_calls == 1 && sends_timed == 1 && sends_timed_blocking == 0, "send=%d timed=%d",
          *host_calls, sends_timed);
    CHECK(calls_poll >= 2, "poll calls %d", calls_poll);
    CHECK(!is_nonblocking((int)fd), "socket must stay blocking after EAGAIN");
    poll_never_ready = 0;
    usleep(20 * 1000);
    CHECK(drain_one(receiver, buffer, sizeof buffer) < 0, "nothing sent before the deadline");
    /* 宿主错误：EMSGSIZE 为内部 -10，同样恢复阻塞标志、不重试。 */
    reset_counts();
    inject_poll_ready = 1;
    inject_send_errno = EMSGSIZE;
    result = send_one(fd, port, 1, 4, deadline_ms(5000));
    CHECK(result == DATAGRAM_TOO_LARGE && *host_calls == 1, "%lld send=%d", result, *host_calls);
    CHECK(!is_nonblocking((int)fd), "socket must stay blocking after an error");
    /* 截止时间已过：不 poll、不发送。 */
    long long expired = koven_test_deadline(0);
    reset_counts();
    CHECK(send_one(fd, port, 1, 4, expired) == TIMED_OUT, "expired send");
    CHECK(calls_poll == 0 && *host_calls == 0, "poll=%d send=%d", calls_poll, *host_calls);
    /* 越界区间：先于时限，不读时钟、不 poll、不发送。 */
    reset_counts();
    CHECK(send_one(fd, port, 4, 2, 0) == INVALID, "crossed range");
    CHECK(send_one(fd, port, -1, 2, 0) == INVALID, "negative start");
    CHECK(send_one(fd, port, 0, 7, 0) == INVALID, "end beyond");
    CHECK(calls_clock == 0 && calls_poll == 0 && *host_calls == 0, "host touched");
    /* 空区间仍然等可写并发出零长度数据报。 */
    reset_counts();
    result = send_one(fd, port, 2, 2, deadline_ms(5000));
    CHECK(result == 0 && *host_calls == 1 && calls_poll >= 1, "empty %lld", result);
    usleep(20 * 1000);
    CHECK(drain_one(receiver, buffer, sizeof buffer) == 0, "zero-length datagram");
    CHECK(drain_one(receiver, buffer, sizeof buffer) < 0, "exactly one empty datagram");
}

static long long send_to_one(long long fd, int port, int start, int end, long long deadline) {
    return koven_test_send_to_timed(fd, payload, 6, start, end, 0, LOOPBACK, family_port(port),
                                    deadline);
}

static long long send_connected_one(long long fd, int port, int start, int end,
                                    long long deadline) {
    (void)port;
    return koven_test_send_timed(fd, payload, 6, start, end, deadline);
}

static void udp_send_to_mode(void) {
    int receiver = plain_receiver();
    int port = port_of(receiver);
    long long fd = koven_test_udp_open(0, LOOPBACK, family_port(0));
    CHECK(fd >= 0, "udp_open %lld", fd);
    check_udp_send_faults(fd, receiver, port, send_to_one, &calls_sendto);
    /* 端点与地址族检查先于时限：IPv6 目标发往 IPv4 socket 为 InvalidInput，不读时钟、不发送。 */
    reset_counts();
    CHECK(koven_test_send_to_timed(fd, payload, 6, 0, 3, 0, 1, (6LL << 16) | port, 0) == INVALID,
          "family mismatch");
    CHECK(koven_test_send_to_timed(fd, payload, 6, 0, 3, 0, LOOPBACK, (5LL << 16) | port, 0) ==
              INVALID,
          "unknown family");
    CHECK(calls_clock == 0 && calls_poll == 0 && calls_sendto == 0, "host touched");
    /* EAFNOSUPPORT 归 InvalidInput（同无时限形态）。 */
    reset_counts();
    inject_poll_ready = 1;
    inject_send_errno = EAFNOSUPPORT;
    CHECK(send_to_one(fd, port, 1, 4, deadline_ms(5000)) == INVALID, "EAFNOSUPPORT");
    /* 空区间的数组存储可以是空指针：helper 传有效的非空指针，发出零长度数据报。 */
    unsigned char buffer[4];
    CHECK(koven_test_send_to_timed(fd, NULL, 0, 0, 0, 0, LOOPBACK, family_port(port),
                                   deadline_ms(5000)) == 0,
          "null empty");
    usleep(20 * 1000);
    CHECK(drain_one(receiver, buffer, sizeof buffer) == 0, "null zero-length datagram");
    koven_test_close(fd);
    close(receiver);
}

static void udp_send_mode(void) {
    int receiver = plain_receiver();
    int port = port_of(receiver);
    long long fd = koven_test_udp_connect(0, LOOPBACK, family_port(port));
    CHECK(fd >= 0, "udp_connect %lld", fd);
    check_udp_send_faults(fd, receiver, port, send_connected_one, &calls_send);
    /* ECONNREFUSED（此前报文被拒的挂起错误）走公共表为 ConnectionRefused。 */
    reset_counts();
    inject_poll_ready = 1;
    inject_send_errno = ECONNREFUSED;
    CHECK(koven_test_send_timed(fd, payload, 6, 0, 1, deadline_ms(5000)) == REFUSED, "refused");
    CHECK(!is_nonblocking((int)fd), "socket must stay blocking after refusal");
    unsigned char buffer[4];
    CHECK(koven_test_send_timed(fd, NULL, 0, 0, 0, deadline_ms(5000)) == 0, "null empty");
    usleep(20 * 1000);
    CHECK(drain_one(receiver, buffer, sizeof buffer) == 0, "null zero-length datagram");
    koven_test_close(fd);
    close(receiver);
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    /* 兜底看门狗：timed_tests.rs 在 60 秒时杀掉子进程；测试进程自己被杀时这里保证不留孤儿进程。 */
    alarm(90);
    const char *mode = argv[1];
    if (strcmp(mode, "deadline") == 0) deadline_mode();
    else if (strcmp(mode, "listener") == 0) listener_mode();
    else if (strcmp(mode, "close") == 0) close_mode(0);
    else if (strcmp(mode, "close-eintr") == 0) close_mode(1);
    else if (strcmp(mode, "accept") == 0) accept_mode();
    else if (strcmp(mode, "read") == 0) read_mode();
    else if (strcmp(mode, "read-faults") == 0) read_faults_mode();
    else if (strcmp(mode, "write") == 0) write_mode();
    else if (strcmp(mode, "connect") == 0) connect_mode();
    else if (strcmp(mode, "connect-timeout") == 0) connect_timeout_mode();
    else if (strcmp(mode, "scope") == 0) scope_mode();
    else if (strcmp(mode, "udp") == 0) udp_mode();
    else if (strcmp(mode, "udp-send-to") == 0) udp_send_to_mode();
    else if (strcmp(mode, "udp-send") == 0) udp_send_mode();
    else return 2;
    printf("ok\n");
    return 0;
}
