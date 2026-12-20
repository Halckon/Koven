/* SPEC-1034：NET3 超时端到端测试的计数垫片（由 net_timed.rs 与导出的 IR 一起链接）。
 * 定义 clock_gettime、socket、getsockname、poll、recv、send、sendto（SPEC-1044）、recvmsg、getaddrinfo 与
 * pthread_create（SPEC-1045 的带时限解析）：计数后经 dlsym(RTLD_NEXT) 转给宿主，
 * 进程退出时把计数写到 stderr。不注入故障。 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <netdb.h>
#include <pthread.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

static int calls_clock, calls_socket, calls_poll, calls_recv, calls_send, calls_sendto, calls_recvmsg;
static int calls_getaddrinfo, calls_thread;
static int calls_getsockname;

static void *next_symbol(const char *name) {
    void *symbol = dlsym(RTLD_NEXT, name);
    if (symbol == NULL) {
        fprintf(stderr, "missing host symbol %s\n", name);
        _exit(2);
    }
    return symbol;
}

int clock_gettime(clockid_t clock, struct timespec *spec) {
    static int (*real)(clockid_t, struct timespec *);
    if (real == NULL) real = (int (*)(clockid_t, struct timespec *))next_symbol("clock_gettime");
    calls_clock++;
    return real(clock, spec);
}

int socket(int domain, int type, int protocol) {
    static int (*real)(int, int, int);
    if (real == NULL) real = (int (*)(int, int, int))next_symbol("socket");
    calls_socket++;
    return real(domain, type, protocol);
}

int getsockname(int fd, struct sockaddr *address, socklen_t *length) {
    static int (*real)(int, struct sockaddr *, socklen_t *);
    if (real == NULL) real = (int (*)(int, struct sockaddr *, socklen_t *))next_symbol("getsockname");
    calls_getsockname++;
    return real(fd, address, length);
}

int poll(struct pollfd *fds, nfds_t count, int timeout) {
    static int (*real)(struct pollfd *, nfds_t, int);
    if (real == NULL) real = (int (*)(struct pollfd *, nfds_t, int))next_symbol("poll");
    calls_poll++;
    return real(fds, count, timeout);
}

ssize_t recv(int fd, void *data, size_t length, int flags) {
    static ssize_t (*real)(int, void *, size_t, int);
    if (real == NULL) real = (ssize_t (*)(int, void *, size_t, int))next_symbol("recv");
    calls_recv++;
    return real(fd, data, length, flags);
}

ssize_t send(int fd, const void *data, size_t length, int flags) {
    static ssize_t (*real)(int, const void *, size_t, int);
    if (real == NULL) real = (ssize_t (*)(int, const void *, size_t, int))next_symbol("send");
    calls_send++;
    return real(fd, data, length, flags);
}

/* SPEC-1044：UDP 的 sendTo 经 sendto。 */
ssize_t sendto(int fd, const void *data, size_t length, int flags, const struct sockaddr *address,
               socklen_t address_length) {
    static ssize_t (*real)(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
    if (real == NULL)
        real = (ssize_t (*)(int, const void *, size_t, int, const struct sockaddr *,
                            socklen_t))next_symbol("sendto");
    calls_sendto++;
    return real(fd, data, length, flags, address, address_length);
}

ssize_t recvmsg(int fd, struct msghdr *message, int flags) {
    static ssize_t (*real)(int, struct msghdr *, int);
    if (real == NULL) real = (ssize_t (*)(int, struct msghdr *, int))next_symbol("recvmsg");
    calls_recvmsg++;
    return real(fd, message, flags);
}

/* SPEC-1045：带时限解析在后台线程里调用 getaddrinfo。 */
int getaddrinfo(const char *host, const char *service, const struct addrinfo *hints,
                struct addrinfo **result) {
    static int (*real)(const char *, const char *, const struct addrinfo *, struct addrinfo **);
    if (real == NULL)
        real = (int (*)(const char *, const char *, const struct addrinfo *,
                        struct addrinfo **))next_symbol("getaddrinfo");
    __atomic_add_fetch(&calls_getaddrinfo, 1, __ATOMIC_SEQ_CST);
    return real(host, service, hints, result);
}

int pthread_create(pthread_t *thread, const pthread_attr_t *attributes, void *(*start)(void *),
                   void *argument) {
    static int (*real)(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *);
    if (real == NULL)
        real = (int (*)(pthread_t *, const pthread_attr_t *, void *(*)(void *),
                        void *))next_symbol("pthread_create");
    calls_thread++;
    return real(thread, attributes, start, argument);
}

/* 兜底看门狗：net_timed.rs 在 60 秒时杀掉进程；测试进程自己被杀时这里保证不留孤儿进程。 */
__attribute__((constructor)) static void watchdog(void) { alarm(90); }

__attribute__((destructor)) static void report(void) {
    fprintf(stderr,
            "trace clock=%d socket=%d getsockname=%d poll=%d recv=%d send=%d sendto=%d recvmsg=%d "
            "getaddrinfo=%d thread=%d\n",
            calls_clock, calls_socket, calls_getsockname, calls_poll, calls_recv, calls_send,
            calls_sendto, calls_recvmsg, __atomic_load_n(&calls_getaddrinfo, __ATOMIC_SEQ_CST), calls_thread);
}
