/* SPEC-1045：带时限解析 helper 的原生驱动（由 resolve_timed_tests.rs 编译并按模式运行）。
 *
 * 驱动自己定义 getaddrinfo 与 freeaddrinfo（不调用宿主解析器）：按 answer 给出固定链表、EAI_NONAME
 * 或成功而空的链表；gate 关闭时 getaddrinfo 阻塞到测试打开它为止。非 sanitizer 构建另包装 pthread_create
 * 计数并可注入失败（sanitizer 构建不包装，以免绕过 ASan 的线程拦截）。描述符泄漏按「打开的描述符数回到
 * 基线」判定（共享块释放时先关闭两个管道描述符再 free）。每个模式成功时只打印 "ok"，失败时打印原因并以
 * 1 退出。计时只断言下界（不早返回）；上界是宽松的防挂死检查。 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

extern long long koven_test_deadline(long long timeout);
extern long long koven_test_resolve(const char *host, long long host_length, unsigned char *raw,
                                    long long raw_length);
extern long long koven_test_resolve_timed(const char *host, long long host_length,
                                          unsigned char *raw, long long raw_length,
                                          long long deadline);

#define INVALID (-1LL)
#define OTHER (-6LL)
#define TIMED_OUT (-11LL)
#define HOST_NOT_FOUND (-12LL)
#define BUSY (-17LL)
#define MS 1000000LL
#define RAW 1216
#define LIMIT 64

static int calls_gai, calls_free, calls_create, fail_create;
/* 0：固定链表；1：EAI_NONAME；2：成功而空的链表。 */
static int answer;
static int gate_closed, gate_entered;
static pthread_mutex_t gate = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t gate_changed = PTHREAD_COND_INITIALIZER;

static int load(int *counter) { return __atomic_load_n(counter, __ATOMIC_SEQ_CST); }
static void bump(int *counter) { __atomic_add_fetch(counter, 1, __ATOMIC_SEQ_CST); }

static void fail(const char *what) {
    printf("%s (gai=%d free=%d create=%d)\n", what, load(&calls_gai), load(&calls_free),
           load(&calls_create));
    exit(1);
}

static void check(int condition, const char *what) {
    if (!condition) fail(what);
}

static long long now_ns(void) {
    struct timespec spec;
    clock_gettime(CLOCK_MONOTONIC, &spec);
    return (long long)spec.tv_sec * 1000000000LL + spec.tv_nsec;
}

static void sleep_ms(long long ms) {
    struct timespec spec = {(time_t)(ms / 1000), (long)(ms % 1000) * 1000000L};
    while (nanosleep(&spec, &spec) != 0 && errno == EINTR) {
    }
}

static int open_fds(void) {
    int count = 0;
    for (int fd = 0; fd < 1024; fd++)
        if (fcntl(fd, F_GETFD) != -1) count++;
    return count;
}

/* 等 condition 成立，至多 seconds 秒。 */
#define WAIT_UNTIL(condition, seconds, what)                                                       \
    do {                                                                                           \
        long long until_ = now_ns() + (seconds) * 1000LL * MS;                                     \
        while (!(condition)) {                                                                     \
            if (now_ns() > until_) fail(what);                                                     \
            sleep_ms(2);                                                                           \
        }                                                                                          \
    } while (0)

static void close_gate(void) {
    pthread_mutex_lock(&gate);
    gate_closed = 1;
    gate_entered = 0;
    pthread_mutex_unlock(&gate);
}

static void open_gate(void) {
    pthread_mutex_lock(&gate);
    gate_closed = 0;
    pthread_cond_broadcast(&gate_changed);
    pthread_mutex_unlock(&gate);
}

static int entered(void) {
    pthread_mutex_lock(&gate);
    int count = gate_entered;
    pthread_mutex_unlock(&gate);
    return count;
}

/* 驱动分配的节点：addrinfo 在前，sockaddr 存储紧随其后。 */
struct node {
    struct addrinfo info;
    struct sockaddr_storage storage;
};

static struct addrinfo **append(struct addrinfo **next, int family, const char *text) {
    struct node *n = calloc(1, sizeof *n);
    if (n == NULL) _exit(94);
    n->info.ai_family = family;
    n->info.ai_socktype = SOCK_STREAM;
    n->info.ai_addr = (struct sockaddr *)&n->storage;
    if (family == AF_INET) {
        struct sockaddr_in *sin = (struct sockaddr_in *)&n->storage;
        sin->sin_family = AF_INET;
        inet_pton(AF_INET, text, &sin->sin_addr);
        n->info.ai_addrlen = sizeof *sin;
    } else {
        struct sockaddr_in6 *sin6 = (struct sockaddr_in6 *)&n->storage;
        sin6->sin6_family = AF_INET6;
        inet_pton(AF_INET6, text, &sin6->sin6_addr);
        n->info.ai_addrlen = sizeof *sin6;
    }
    *next = &n->info;
    return &n->info.ai_next;
}

int getaddrinfo(const char *host, const char *service, const struct addrinfo *hints,
                struct addrinfo **result) {
    (void)service;
    (void)hints;
    bump(&calls_gai);
    pthread_mutex_lock(&gate);
    gate_entered++;
    while (gate_closed) pthread_cond_wait(&gate_changed, &gate);
    pthread_mutex_unlock(&gate);
    if (strcmp(host, "example.test") != 0) return EAI_FAIL;
    int mode = __atomic_load_n(&answer, __ATOMIC_SEQ_CST);
    if (mode == 1) return EAI_NONAME;
    struct addrinfo *head = NULL;
    if (mode == 0) {
        struct addrinfo **next = &head;
        next = append(next, AF_INET, "127.0.0.1");
        next = append(next, AF_INET6, "::1");
        next = append(next, AF_INET, "127.0.0.1");
        next = append(next, AF_INET, "10.0.0.1");
    }
    *result = head;
    return 0;
}

void freeaddrinfo(struct addrinfo *list) {
    bump(&calls_free);
    while (list != NULL) {
        struct addrinfo *next = list->ai_next;
        free(list);
        list = next;
    }
}

#ifndef KOVEN_SANITIZE
int pthread_create(pthread_t *thread, const pthread_attr_t *attributes, void *(*start)(void *),
                   void *argument) {
    static int (*real)(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *);
    if (real == NULL)
        real = (int (*)(pthread_t *, const pthread_attr_t *, void *(*)(void *),
                        void *))dlsym(RTLD_NEXT, "pthread_create");
    if (real == NULL) _exit(2);
    bump(&calls_create);
    if (load(&fail_create)) return EAGAIN;
    return real(thread, attributes, start, argument);
}
#endif

static const char HOST[] = "example.test";

static long long timed(unsigned char *raw, long long length, long long deadline) {
    return koven_test_resolve_timed(HOST, (long long)strlen(HOST), raw, length, deadline);
}

static long long untimed(unsigned char *raw, long long length) {
    return koven_test_resolve(HOST, (long long)strlen(HOST), raw, length);
}

static int untouched(const unsigned char *raw, long long length) {
    for (long long i = 0; i < length; i++)
        if (raw[i] != 0xaa) return 0;
    return 1;
}

/* 同一宿主答复：带时限与无时限的返回值与数组逐字节相同；成功恰好一次 freeaddrinfo，失败与空链表不释放。 */
static void mode_match(void) {
    int baseline = open_fds();
    for (int mode = 0; mode < 3; mode++) {
        answer = mode;
        static const long long lengths[] = {19, 38, RAW};
        for (int which = 0; which < 3; which++) {
            long long length = lengths[which];
            unsigned char plain[RAW], timely[RAW];
            memset(plain, 0xaa, sizeof plain);
            memset(timely, 0xaa, sizeof timely);
            int frees = load(&calls_free);
            long long a = untimed(plain, length);
            long long b = timed(timely, length, koven_test_deadline(5000 * MS));
            check(a == b, "timed and untimed results differ");
            check(memcmp(plain, timely, sizeof plain) == 0, "timed and untimed arrays differ");
            if (mode == 0) {
                check(a == (length == 19 ? 1 : length == 38 ? 2 : 3), "unexpected count");
                check(load(&calls_free) == frees + 2, "each success frees once");
            } else {
                check(a == (mode == 1 ? HOST_NOT_FOUND : OTHER), "unexpected failure status");
                check(load(&calls_free) == frees, "failures free nothing");
            }
        }
    }
    WAIT_UNTIL(open_fds() == baseline, 5, "pipe descriptors left open");
    puts("ok");
}

/* 截止时间已过：-11，不起线程、不查询；输入检查先于时钟（越界即使截止时间已过也是 InvalidInput）。 */
static void mode_past(void) {
    int baseline = open_fds();
    unsigned char raw[RAW];
    memset(raw, 0xaa, sizeof raw);
    check(timed(raw, RAW, 0) == TIMED_OUT, "past deadline must time out");
    check(timed(raw, RAW, koven_test_deadline(0)) == TIMED_OUT, "deadline now must time out");
    check(timed(raw, 18, 0) == INVALID, "short array precedes the clock");
    check(koven_test_resolve_timed(HOST, 0, raw, RAW, 0) == INVALID, "empty host precedes the clock");
    check(koven_test_resolve_timed(HOST, 255, raw, RAW, koven_test_deadline(5000 * MS)) == INVALID,
          "long host is invalid");
    check(load(&calls_gai) == 0 && load(&calls_create) == 0, "no thread and no lookup");
    check(untouched(raw, RAW), "array untouched");
    check(open_fds() == baseline, "no descriptors");
    puts("ok");
}

/* 查询阻塞：到期返回 -11、不早返回、不等查询结束、数组不变；放行后后台线程释放链表与共享块。 */
static void mode_expire(void) {
    int baseline = open_fds();
    answer = 0;
    close_gate();
    unsigned char raw[RAW];
    memset(raw, 0xaa, sizeof raw);
    long long start = now_ns();
    long long status = timed(raw, RAW, koven_test_deadline(200 * MS));
    long long waited = now_ns() - start;
    check(status == TIMED_OUT, "blocked lookup must time out");
    check(waited >= 200 * MS, "returned early");
    check(waited < 3000 * MS, "waited for the lookup");
    check(untouched(raw, RAW), "array untouched after expiry");
    WAIT_UNTIL(entered() == 1, 5, "the worker reached the lookup");
    check(load(&calls_free) == 0, "nothing freed yet");
    check(open_fds() == baseline + 2, "abandoned block keeps its pipe");
    open_gate();
    WAIT_UNTIL(load(&calls_free) == 1, 5, "worker must free the list");
    WAIT_UNTIL(open_fds() == baseline, 5, "worker must free the block");
    /* 之后照常解析。 */
    check(timed(raw, RAW, koven_test_deadline(5000 * MS)) == 3, "later lookup succeeds");
    check(load(&calls_free) == 2, "later lookup frees once");
    WAIT_UNTIL(open_fds() == baseline, 5, "descriptors back to baseline");
    puts("ok");
}

static void *release_later(void *argument) {
    (void)argument;
    sleep_ms(100);
    open_gate();
    return NULL;
}

/* 截止时间之前完成：等到结果，结果同无时限形态；失败答复同样不释放。 */
static void mode_complete(void) {
    int baseline = open_fds();
    for (int mode = 0; mode < 2; mode++) {
        answer = mode;
        unsigned char plain[RAW], timely[RAW];
        memset(plain, 0xaa, sizeof plain);
        memset(timely, 0xaa, sizeof timely);
        long long expected = untimed(plain, RAW);
        close_gate();
        pthread_t helper;
        check(pthread_create(&helper, NULL, release_later, NULL) == 0, "helper thread");
        long long start = now_ns();
        long long status = timed(timely, RAW, koven_test_deadline(5000 * MS));
        long long waited = now_ns() - start;
        pthread_join(helper, NULL);
        check(status == expected, "completed lookup returns the untimed result");
        check(memcmp(plain, timely, sizeof plain) == 0, "completed lookup writes the same bytes");
        check(waited >= 100 * MS && waited < 3000 * MS, "waited for the lookup, not the deadline");
    }
    check(load(&calls_free) == 2, "one free per successful lookup");
    WAIT_UNTIL(open_fds() == baseline, 5, "descriptors back to baseline");
    puts("ok");
}

/* 64 个放弃查询后新的带时限解析立即返回 -17，不起线程、不查询；后台线程结束后恢复。 */
static void mode_cap(void) {
    int baseline = open_fds();
    answer = 0;
    close_gate();
    unsigned char raw[RAW];
    for (int i = 0; i < LIMIT; i++)
        check(timed(raw, RAW, koven_test_deadline(10 * MS)) == TIMED_OUT, "blocked lookups time out");
    WAIT_UNTIL(entered() == LIMIT, 5, "every worker reached the lookup");
    int lookups = load(&calls_gai);
    int creates = load(&calls_create);
    long long start = now_ns();
    memset(raw, 0xaa, sizeof raw);
    check(timed(raw, RAW, koven_test_deadline(5000 * MS)) == BUSY, "the cap rejects a new lookup");
    check(now_ns() - start < 1000 * MS, "the cap does not wait");
    check(load(&calls_gai) == lookups && load(&calls_create) == creates, "no thread past the cap");
    check(untouched(raw, RAW), "array untouched at the cap");
    check(open_fds() == baseline + 2 * LIMIT, "each abandoned lookup keeps one pipe");
    open_gate();
    WAIT_UNTIL(load(&calls_free) == LIMIT, 10, "every worker frees its list");
    WAIT_UNTIL(open_fds() == baseline, 10, "every worker frees its block");
    check(timed(raw, RAW, koven_test_deadline(5000 * MS)) == 3, "lookups recover after the workers end");
    WAIT_UNTIL(open_fds() == baseline, 5, "descriptors back to baseline");
    puts("ok");
}

#ifndef KOVEN_SANITIZE
/* pthread_create 失败：Other，不查询、不泄漏描述符或共享块。 */
static void mode_spawn_fail(void) {
    int baseline = open_fds();
    unsigned char raw[RAW];
    memset(raw, 0xaa, sizeof raw);
    fail_create = 1;
    check(timed(raw, RAW, koven_test_deadline(5000 * MS)) == OTHER, "spawn failure is Other");
    fail_create = 0;
    check(load(&calls_create) == 1 && load(&calls_gai) == 0, "one failed spawn, no lookup");
    check(untouched(raw, RAW), "array untouched");
    check(open_fds() == baseline, "no descriptors left");
    check(timed(raw, RAW, koven_test_deadline(5000 * MS)) == 3, "later lookup succeeds");
    puts("ok");
}
#endif

/* 进程退出时后台线程仍阻塞在 getaddrinfo：共享块经该线程可达，LSan 不报泄漏。 */
static void mode_exit_blocked(void) {
    answer = 0;
    close_gate();
    unsigned char raw[RAW];
    check(timed(raw, RAW, koven_test_deadline(20 * MS)) == TIMED_OUT, "blocked lookup times out");
    WAIT_UNTIL(entered() == 1, 5, "the worker reached the lookup");
    puts("ok");
    fflush(stdout);
    exit(0);
}

int main(int argc, char **argv) {
    alarm(90);
    if (argc != 2) return 2;
    const char *mode = argv[1];
    if (strcmp(mode, "match") == 0) mode_match();
    else if (strcmp(mode, "past") == 0) mode_past();
    else if (strcmp(mode, "expire") == 0) mode_expire();
    else if (strcmp(mode, "complete") == 0) mode_complete();
    else if (strcmp(mode, "cap") == 0) mode_cap();
#ifndef KOVEN_SANITIZE
    else if (strcmp(mode, "spawn-fail") == 0) mode_spawn_fail();
#endif
    else if (strcmp(mode, "exit-blocked") == 0) mode_exit_blocked();
    else {
        printf("unknown mode %s\n", mode);
        return 1;
    }
    return 0;
}
