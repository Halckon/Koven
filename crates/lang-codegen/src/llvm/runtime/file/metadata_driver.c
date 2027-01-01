#define _POSIX_C_SOURCE 200809L
#define _DEFAULT_SOURCE
#define _DARWIN_C_SOURCE
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

/* SPEC-1595：koven.file.metadata／handle_metadata／koven.directory.create 的宿主合同。
 * fstatat、fstat、mkdir 在 helper 里改名为 test_*，这里按开关注入 EINTR、时间字段与错误。 */

struct handle { int64_t size; unsigned char *data; };

extern int64_t file_metadata(const char *, int64_t, int);
extern int64_t handle_metadata(int64_t);
extern int directory_create(const char *, int64_t, int);

static int stat_eintr, fstat_eintr, mkdir_eintr;
static int override_time;
static int64_t time_sec, time_nsec;
static int mkdir_calls, mkdir_fail_at, mkdir_fail_errno;
static int recheck_as_file, recheck_errno, recheck_calls;

static void adjust(struct stat *info) {
    if (!override_time) return;
#ifdef __APPLE__
    info->st_mtimespec.tv_sec = time_sec;
    info->st_mtimespec.tv_nsec = time_nsec;
#else
    info->st_mtim.tv_sec = time_sec;
    info->st_mtim.tv_nsec = time_nsec;
#endif
}

int test_fstatat(int dir, const char *path, struct stat *info, int flags) {
    if (stat_eintr) { stat_eintr = 0; errno = EINTR; return -1; }
    if (flags == 0 && mkdir_calls > 0) {
        recheck_calls++;
        if (recheck_errno) { errno = recheck_errno; return -1; }
    }
    int rc = fstatat(dir, path, info, flags);
    if (!rc && flags == 0 && mkdir_calls > 0 && recheck_as_file) {
        info->st_mode = (info->st_mode & ~S_IFMT) | S_IFREG;
    }
    if (!rc) adjust(info);
    return rc;
}

int test_fstat(int fd, struct stat *info) {
    if (fstat_eintr) { fstat_eintr = 0; errno = EINTR; return -1; }
    int rc = fstat(fd, info);
    if (!rc) adjust(info);
    return rc;
}

int test_mkdir(const char *path, mode_t mode) {
    mkdir_calls++;
    if (mkdir_eintr) { mkdir_eintr = 0; errno = EINTR; return -1; }
    if (mkdir_fail_at && mkdir_calls == mkdir_fail_at) { errno = mkdir_fail_errno; return -1; }
    return mkdir(path, mode);
}

static void reset(void) {
    stat_eintr = fstat_eintr = mkdir_eintr = 0;
    override_time = 0;
    mkdir_calls = mkdir_fail_at = mkdir_fail_errno = 0;
    recheck_as_file = recheck_errno = recheck_calls = 0;
}

static int64_t field(int64_t raw, int offset) {
    struct handle *h = (struct handle *)(intptr_t)raw;
    assert(h->size == 40);
    int64_t value;
    memcpy(&value, h->data + offset, 8);
    return value;
}
static int kind(int64_t raw) { return ((struct handle *)(intptr_t)raw)->data[0]; }
static int flags(int64_t raw) { return ((struct handle *)(intptr_t)raw)->data[1]; }
static void release(int64_t raw) {
    struct handle *h = (struct handle *)(intptr_t)raw;
    free(h->data);
    free(h);
}

static int64_t meta(const char *path, int follow) {
    return file_metadata(path, (int64_t)strlen(path), follow);
}
static int create(const char *path, int all) {
    return directory_create(path, (int64_t)strlen(path), all);
}
static int is_dir(const char *path) {
    struct stat info;
    return stat(path, &info) == 0 && S_ISDIR(info.st_mode);
}
static int exists(const char *path) {
    struct stat info;
    return lstat(path, &info) == 0;
}
static void write_file(const char *path, const char *text) {
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    assert(fd >= 0);
    assert(write(fd, text, strlen(text)) == (ssize_t)strlen(text));
    close(fd);
}

static void check_time(int64_t sec, int64_t nsec, int present, int64_t expected) {
    reset();
    override_time = 1;
    time_sec = sec;
    time_nsec = nsec;
    int64_t raw = meta("ten.txt", 1);
    assert(raw > 0);
    assert(((flags(raw) & 2) != 0) == present);
    assert(field(raw, 16) == (present ? expected : 0));
    assert(kind(raw) == 0 && (flags(raw) & 1) && field(raw, 8) == 10);
    release(raw);
}

int main(void) {
    write_file("ten.txt", "0123456789");
    assert(symlink("ten.txt", "link") == 0);
    assert(symlink("missing-target", "dangling") == 0);
    assert(mkdir("dir", 0755) == 0);
    assert(symlink("dir", "dirlink") == 0);

    /* 路径元数据：stat 跟随、lstat 不跟随；EINTR 重试；不存在为 NotFound。 */
    reset();
    stat_eintr = 1;
    int64_t raw = meta("link", 1);
    assert(raw > 0 && kind(raw) == 0 && field(raw, 8) == 10);
    struct stat real;
    assert(stat("ten.txt", &real) == 0);
#ifdef __APPLE__
    int64_t real_nanos = (int64_t)real.st_mtimespec.tv_sec * 1000000000 + real.st_mtimespec.tv_nsec;
#else
    int64_t real_nanos = (int64_t)real.st_mtim.tv_sec * 1000000000 + real.st_mtim.tv_nsec;
#endif
    assert((flags(raw) & 3) == 3 && field(raw, 16) == real_nanos);
    assert(field(raw, 24) == (int64_t)(uint64_t)real.st_dev && field(raw, 32) == (int64_t)real.st_ino);
    release(raw);
    raw = meta("link", 0);
    assert(raw > 0 && kind(raw) == 2 && (flags(raw) & 1) == 0 && field(raw, 8) == 0);
    release(raw);
    raw = meta("dir", 1);
    assert(raw > 0 && kind(raw) == 1 && (flags(raw) & 1) == 0);
    release(raw);
    assert(meta("missing", 1) == -1);
    assert(meta("", 1) == -1);
    assert(meta("dangling", 1) == -1);
    raw = meta("/dev/null", 1);
    assert(raw > 0 && kind(raw) == 3 && (flags(raw) & 1) == 0);
    release(raw);

    /* §3.4 边界表：128 位乘加，最后检查 Long 范围；纳秒越界无值。 */
    check_time(INT64_C(9223372036), INT64_C(854775807), 1, INT64_MAX);
    check_time(INT64_C(9223372036), INT64_C(854775808), 0, 0);
    check_time(INT64_C(-9223372037), INT64_C(145224192), 1, INT64_MIN);
    check_time(INT64_C(-9223372037), INT64_C(145224191), 0, 0);
    check_time(0, INT64_C(1000000000), 0, 0);
    check_time(INT64_C(-315619200), 0, 1, INT64_C(-315619200) * 1000000000); /* 1960-01-01 */
    check_time(INT64_MAX, 0, 0, 0);

    /* 已打开描述符：fstat 同一描述符，不移动位置，不按路径重查。 */
    reset();
    int fd = open("ten.txt", O_RDONLY);
    assert(fd >= 0);
    char buffer[3];
    assert(read(fd, buffer, 3) == 3);
    assert(rename("ten.txt", "moved.txt") == 0);
    write_file("ten.txt", "a much longer replacement file\n");
    fstat_eintr = 1;
    raw = handle_metadata(fd);
    assert(raw > 0 && kind(raw) == 0 && field(raw, 8) == 10);
    release(raw);
    assert(lseek(fd, 0, SEEK_CUR) == 3);
    assert(unlink("moved.txt") == 0);
    raw = handle_metadata(fd);
    assert(raw > 0 && field(raw, 8) == 10);
    release(raw);
    close(fd);
    assert(handle_metadata(fd) == -18); /* SPEC-1597：EBADF 有独立的码，对外仍是 Other。 */

    /* 单级创建：新建成功；已存在（目录、文件、根）为 ALREADY_EXISTS；父不存在与空路径为 NotFound。 */
    reset();
    mkdir_eintr = 1;
    assert(create("single", 0) == 0 && is_dir("single"));
    assert(create("single", 0) == -12);
    assert(create("ten.txt", 0) == -12);
    assert(create("/", 0) == -12);
    assert(create("missing/x", 0) == -1 && !exists("missing"));
    assert(create("", 0) == -1);

    /* 逐级创建。 */
    reset();
    assert(create("a/b/c", 1) == 0 && is_dir("a/b/c"));
    assert(create("a/b/c", 1) == 0);
    assert(create("a//b/c//", 1) == 0);
    assert(create("/", 1) == 0 && create("//", 1) == 0 && create(".", 1) == 0);
    assert(create("", 1) == -1);
    assert(create("dirlink", 1) == 0 && create("dirlink/x", 1) == 0 && is_dir("dir/x"));
    assert(create("ten.txt", 1) == -13);
    assert(create("ten.txt/x/y", 1) == -13 && !exists("ten.txt/x"));
    assert(create("link", 1) == -13 && exists("link"));
    assert(create("dangling", 1) == -1);
    char absolute[4096];
    assert(getcwd(absolute, sizeof absolute) != NULL);
    strcat(absolute, "/abs/deep");
    assert(create(absolute, 1) == 0 && is_dir("abs/deep"));

    /* 注入：第二级 mkdir 失败，已建成的第一级保留（不回滚）。 */
    reset();
    mkdir_fail_at = 2;
    mkdir_fail_errno = EIO;
    assert(create("n/m/k", 1) == -5);
    assert(is_dir("n") && !exists("n/m"));
    /* 注入：EEXIST 之后对象被换成普通文件。 */
    reset();
    recheck_as_file = 1;
    assert(create("a/b", 1) == -13);
    /* 注入：EEXIST 之后对象消失；复核失败直接分类，不重试 mkdir。 */
    reset();
    recheck_errno = ENOENT;
    assert(create("a", 1) == -1);
    assert(mkdir_calls == 1 && recheck_calls == 1);
    /* 权限：已存在的 0555 目录下继续创建（root 跳过）。 */
    reset();
    if (geteuid() != 0) {
        assert(mkdir("locked", 0555) == 0);
        assert(create("locked/b/c", 1) == -2 && !exists("locked/b"));
    }
    puts("ok");
    return 0;
}
