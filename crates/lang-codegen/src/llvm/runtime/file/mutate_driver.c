#define _POSIX_C_SOURCE 200809L
#define _DEFAULT_SOURCE
#define _DARWIN_C_SOURCE
#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

/* SPEC-1598：koven.file.remove／rename／sink_sync／read_chunk_at／mapping_read_slice 与排他 create
 * 的宿主合同。unlink、rename、不替换改名、fstatat、fsync、pread 在 helper 里改名为 test_*，按开关注入。 */

struct handle { int64_t size; unsigned char *data; };

extern int file_remove(const char *, int64_t);
extern int file_rename(const char *, int64_t, const char *, int64_t, int);
extern int handle_sync(int64_t);
extern int64_t read_at(int64_t, int64_t, int);
extern int64_t read_slice(int64_t, int64_t, int);
extern int64_t file_create(const char *, int64_t);

/* 每个桩：eintr 为待注入的 EINTR 次数；fail 非零时以该 errno 失败一次。 */
static int unlink_eintr, unlink_fail, unlink_calls;
static int stat_fail, stat_calls;
static int rename_eintr, rename_fail, rename_calls;
static int exclusive_eintr, exclusive_fail, exclusive_calls;
static int sync_eintr, sync_fail, sync_calls, sync_fd;
static int pread_eintr, pread_fail, pread_calls, pread_short;
static int64_t pread_offset;
static size_t pread_count;

int test_unlink(const char *path) {
    unlink_calls++;
    if (unlink_eintr) { unlink_eintr--; errno = EINTR; return -1; }
    if (unlink_fail) { errno = unlink_fail; unlink_fail = 0; return -1; }
    return unlink(path);
}

int test_fstatat(int dir, const char *path, struct stat *info, int flags) {
    stat_calls++;
    assert(flags == AT_SYMLINK_NOFOLLOW);
    if (stat_fail) { errno = stat_fail; stat_fail = 0; return -1; }
    return fstatat(dir, path, info, flags);
}

int test_rename(const char *from, const char *to) {
    rename_calls++;
    if (rename_eintr) { rename_eintr--; errno = EINTR; return -1; }
    if (rename_fail) { errno = rename_fail; rename_fail = 0; return -1; }
    return rename(from, to);
}

static int exclusive(const char *from, const char *to) {
    exclusive_calls++;
    if (exclusive_eintr) { exclusive_eintr--; errno = EINTR; return -1; }
    if (exclusive_fail) { errno = exclusive_fail; exclusive_fail = 0; return -1; }
#ifdef __APPLE__
    return renamex_np(from, to, RENAME_EXCL);
#else
    return (int)syscall(SYS_renameat2, AT_FDCWD, from, AT_FDCWD, to, 1);
#endif
}

#ifdef __APPLE__
int test_renamex_np(const char *from, const char *to, unsigned int flags) {
    assert(flags == RENAME_EXCL);
    return exclusive(from, to);
}
#else
long test_syscall(long number, ...) {
    va_list args;
    va_start(args, number);
    long old_dir = va_arg(args, long);
    const char *from = va_arg(args, const char *);
    long new_dir = va_arg(args, long);
    const char *to = va_arg(args, const char *);
    long flags = va_arg(args, long);
    va_end(args);
    assert(number == SYS_renameat2);
    assert(old_dir == AT_FDCWD && new_dir == AT_FDCWD);
    assert(flags == 1);
    return exclusive(from, to);
}
#endif

int test_fsync(int fd) {
    sync_calls++;
    sync_fd = fd;
    if (sync_eintr) { sync_eintr--; errno = EINTR; return -1; }
    if (sync_fail) { errno = sync_fail; sync_fail = 0; return -1; }
    return fsync(fd);
}

ssize_t test_pread(int fd, void *buffer, size_t count, off_t offset) {
    pread_calls++;
    pread_offset = offset;
    pread_count = count;
    if (pread_eintr) { pread_eintr--; errno = EINTR; return -1; }
    if (pread_fail) { errno = pread_fail; pread_fail = 0; return -1; }
    if (pread_short && count > 1) { count = 1; }
    return pread(fd, buffer, count, offset);
}

static void touch(const char *path) {
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    assert(fd >= 0);
    assert(write(fd, path, strlen(path)) == (ssize_t)strlen(path));
    close(fd);
}

static int exists(const char *path) {
    struct stat info;
    return lstat(path, &info) == 0;
}

static int removed(const char *path) { return file_remove(path, (int64_t)strlen(path)); }

static int renamed(const char *from, const char *to, int replace) {
    return file_rename(from, (int64_t)strlen(from), to, (int64_t)strlen(to), replace);
}

static void check_remove(void) {
    touch("a");
    assert(removed("a") == 0 && !exists("a"));
    assert(removed("a") == -1);
    /* 末段链接删链接本身。 */
    assert(mkdir("d", 0755) == 0);
    assert(symlink("d", "link") == 0);
    assert(removed("link") == 0 && !exists("link") && exists("d"));
    /* 真实宿主：Linux EISDIR、macOS EPERM 复核，均为 -11，目录保留。 */
    stat_calls = 0;
    assert(removed("d") == -21 && exists("d"));
    /* 注入 macOS 形态：EPERM 后复核是目录才报 -11；普通文件或复核失败仍是 PermissionDenied。 */
    unlink_fail = EPERM; stat_calls = 0;
    assert(removed("d") == -21 && stat_calls == 1);
    touch("f");
    unlink_fail = EPERM; stat_calls = 0;
    assert(removed("f") == -2 && stat_calls == 1 && exists("f"));
    unlink_fail = EPERM; stat_fail = ENOENT;
    assert(removed("d") == -2);
    /* EISDIR 直接报 -11，不复核；EACCES 不复核。 */
    unlink_fail = EISDIR; stat_calls = 0;
    assert(removed("f") == -21 && stat_calls == 0);
    unlink_fail = EACCES; stat_calls = 0;
    assert(removed("f") == -2 && stat_calls == 0);
    unlink_eintr = 2; unlink_calls = 0;
    assert(removed("f") == 0 && unlink_calls == 3 && !exists("f"));
    assert(rmdir("d") == 0);
}

static void check_rename(void) {
    touch("x");
    rename_eintr = 1; rename_calls = 0;
    assert(renamed("x", "y", 1) == 0 && rename_calls == 2 && exists("y") && !exists("x"));
    touch("z");
    assert(renamed("y", "z", 1) == 0 && !exists("y") && exists("z"));
    rename_fail = ENOTEMPTY; assert(renamed("z", "w", 1) == -25);
    rename_fail = EEXIST; assert(renamed("z", "w", 1) == -25);
    rename_fail = EXDEV; assert(renamed("z", "w", 1) == -24);
    rename_fail = EINVAL; assert(renamed("z", "w", 1) == -5);
    /* 不替换：目标已存在 EEXIST（-19），目标不变；不存在时改名成功。 */
    touch("other");
    exclusive_calls = 0; rename_calls = 0;
    assert(renamed("z", "other", 0) == -20 && exists("z") && exclusive_calls == 1 && rename_calls == 0);
    exclusive_eintr = 1; exclusive_calls = 0;
    assert(renamed("z", "fresh", 0) == 0 && exclusive_calls == 2 && exists("fresh") && !exists("z"));
    /* 目录照宿主语义放行，不预先 stat。 */
    assert(mkdir("dir", 0755) == 0);
    stat_calls = 0;
    assert(renamed("dir", "dir2", 0) == 0 && exists("dir2") && stat_calls == 0);
    /* 宿主不支持时明确失败，不回退为 rename。 */
    int unsupported[] = { ENOSYS, ENOTSUP, EOPNOTSUPP };
    for (size_t i = 0; i < sizeof unsupported / sizeof *unsupported; i++) {
        exclusive_fail = unsupported[i]; rename_calls = 0;
        assert(renamed("fresh", "moved", 0) == -27 && rename_calls == 0 && exists("fresh") && !exists("moved"));
    }
    exclusive_fail = EINVAL; assert(renamed("fresh", "moved", 0) == -28 && exists("fresh"));
    exclusive_fail = ENOTEMPTY; assert(renamed("fresh", "moved", 0) == -25);
    exclusive_fail = ENOENT; assert(renamed("fresh", "moved", 0) == -1);
    assert(renamed("missing", "moved", 0) == -1);
    unlink("fresh"); unlink("other"); rmdir("dir2");
}

static void check_sync(void) {
    int fd = open("synced", O_WRONLY | O_CREAT | O_TRUNC, 0644);
    assert(fd >= 0);
    sync_eintr = 1; sync_calls = 0;
    assert(handle_sync(fd) == 0 && sync_calls == 2 && sync_fd == fd);
    sync_fail = EIO; assert(handle_sync(fd) == -5);
    sync_fail = ENOSPC; assert(handle_sync(fd) == -22);
    sync_fail = EBADF; assert(handle_sync(fd) == -18);
    close(fd);
    assert(handle_sync(fd) == -18);
    unlink("synced");
}

static void check_read_at(void) {
    int fd = open("data", O_RDWR | O_CREAT | O_TRUNC, 0644);
    assert(fd >= 0 && write(fd, "0123456789", 10) == 10);
    assert(lseek(fd, 2, SEEK_SET) == 2);
    int64_t got = read_at(fd, 3, 4);
    assert(got > 0 && pread_offset == 3);
    struct handle *chunk = (struct handle *)(intptr_t)got;
    assert(chunk->size == 4 && memcmp(chunk->data, "3456", 4) == 0);
    free(chunk->data); free(chunk);
    /* 不移动共享读取位置。 */
    assert(lseek(fd, 0, SEEK_CUR) == 2);
    /* 短读按原样交付。 */
    got = read_at(fd, 8, 100);
    chunk = (struct handle *)(intptr_t)got;
    assert(got > 0 && chunk->size == 2 && memcmp(chunk->data, "89", 2) == 0);
    free(chunk->data); free(chunk);
    assert(read_at(fd, 10, 4) == -7);
    assert(read_at(fd, 1000, 4) == -7);
    pread_eintr = 2; pread_calls = 0;
    got = read_at(fd, 0, 1);
    assert(got > 0 && pread_calls == 3);
    chunk = (struct handle *)(intptr_t)got;
    assert(chunk->size == 1 && chunk->data[0] == '0');
    free(chunk->data); free(chunk);
    pread_fail = ESPIPE; assert(read_at(fd, 0, 1) == -19);
    /* offset + 长度截到 Long 上限之内；offset 为上限时以 0 字节询问宿主（EOF），不自行返回。 */
    pread_calls = 0;
    assert(read_at(fd, INT64_MAX, 4) == -7 && pread_calls == 1 && pread_count == 0 && pread_offset == INT64_MAX);
    assert(read_at(fd, INT64_MAX - 2, 100) == -7 && pread_count == 2);
    pread_fail = ESPIPE; assert(read_at(fd, INT64_MAX, 4) == -19);
    /* FileMapping 切片：读满请求字节，短读继续，打开后变短报 EOF（-7），不移动偏移。 */
    pread_short = 1; pread_calls = 0;
    got = read_slice(fd, 3, 4);
    assert(got > 0 && pread_calls == 4);
    chunk = (struct handle *)(intptr_t)got;
    assert(chunk->size == 4 && memcmp(chunk->data, "3456", 4) == 0);
    free(chunk->data); free(chunk);
    pread_short = 0;
    assert(lseek(fd, 0, SEEK_CUR) == 2);
    assert(read_slice(fd, 8, 4) == -7);
    assert(read_slice(fd, 0, 0) == -10 && read_slice(fd, -1, 1) == -10);
    pread_eintr = 1; got = read_slice(fd, 9, 1);
    chunk = (struct handle *)(intptr_t)got;
    assert(got > 0 && chunk->size == 1 && chunk->data[0] == '9');
    free(chunk->data); free(chunk);
    pread_fail = EIO; assert(read_slice(fd, 0, 1) == -5);
    close(fd);
    assert(read_slice(fd, 0, 1) == -18);
    assert(read_at(fd, 0, 1) == -18);
    int pipes[2];
    assert(pipe(pipes) == 0 && write(pipes[1], "p", 1) == 1);
    assert(read_at(pipes[0], 0, 1) == -19);
    assert(read_at(pipes[0], INT64_MAX, 4) == -19);
    close(pipes[0]); close(pipes[1]);
    unlink("data");
}

static void check_exclusive_create(void) {
    int64_t fd = file_create("made", 4);
    assert(fd >= 0);
    close((int)fd);
    assert(file_create("made", 4) == -20);
    assert(symlink("nowhere", "dangling") == 0);
    assert(file_create("dangling", 8) == -20 && !exists("nowhere"));
    assert(file_create("missing/made", 12) == -1);
    unlink("made"); unlink("dangling");
}

int main(void) {
    check_remove();
    check_rename();
    check_sync();
    check_read_at();
    check_exclusive_create();
    puts("ok");
    return 0;
}
