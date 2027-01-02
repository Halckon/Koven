#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <stdint.h>
#include <errno.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <string.h>
#include <unistd.h>

extern int file_write(const char *, size_t, const char *, size_t);
extern int stdout_write(const char *, size_t);
extern int stderr_write(const char *, size_t);

extern int write_at(const char *, size_t, const char *, size_t, off_t);
extern int sync_file(const char *, size_t);
extern int sync_directory(const char *, size_t);
extern int64_t sink_open(const char *, size_t, int);
extern int sink_write(int64_t, const char *, int64_t);
extern int file_close(int64_t);

static int stat_calls, negative_size, seek_calls, sync_calls, sync_error;
int test_fstat(int fd, struct stat *info) {
    if (++stat_calls == 1) { errno = EINTR; return -1; }
    int rc = fstat(fd, info);
    if (!rc && negative_size) info->st_size = -1;
    return rc;
}

off_t test_lseek(int fd, off_t pos, int whence) {
    assert(pos == 2 && whence == SEEK_SET);
    if (++seek_calls == 1) { errno = EINTR; return -1; }
    return lseek(fd, pos, whence);
}

int test_fsync(int fd) {
    assert(fcntl(fd, F_GETFD) != -1);
    if (++sync_calls == 1) { errno = EINTR; return -1; }
    if (sync_error) { errno = sync_error; return -1; }
    return 0;
}

static int write_error;
static int closes;
static const char payload[] = {'a', 0, (char)0xff, 'b', '\n'};
static int scripted, calls, expected_fd;
static size_t offset;
static int close_error = EACCES;

ssize_t test_write(int fd, const void *bytes, size_t length) {
    if (scripted) {
        /* A short prefix is committed. Interrupting the suffix must leave
           the offset unchanged and must not replay the prefix. */
        assert(expected_fd < 0 ? fd > STDERR_FILENO : fd == expected_fd);
        assert(offset < sizeof payload && length == sizeof payload - offset);
        assert(memcmp(bytes, payload + offset, length) == 0);
        calls++;
        if (calls == 2 || (calls == 3 && write_error)) {
            errno = calls == 2 ? EINTR : write_error;
            return -1;
        }
        size_t n = length > 2 ? 2 : length;
        if (expected_fd < 0) assert(write(fd, bytes, n) == (ssize_t)n);
        offset += n;
        return (ssize_t)n;
    }
    assert(fd >= 0 && length == 1 && *(const char *)bytes == 'x');
    if (write_error == -1) return 0; /* 无进展，不能重试或误报成功。 */
    if (!write_error) return (ssize_t)length;
    errno = write_error;
    return -1;
}

/* 关闭成功后模拟另一种失败，只有写入成功时才能观察到它。 */
int test_close(int fd) {
    assert(close(fd) == 0);
    closes++;
    if (!close_error) return 0;
    errno = close_error;
    return -1;
}

static int file_status(int error) {
    write_error = error;
    closes = 0;
    int status = file_write("out", 3, "x", 1);
    assert(closes == 1);
    return status;
}

static void check_progress(int fd, int error, int expected) {
    scripted = 1;
    expected_fd = fd;
    write_error = error;
    close_error = error ? EACCES : 0;
    offset = calls = closes = 0;
    int result = fd == STDOUT_FILENO ? stdout_write(payload, sizeof payload)
        : fd == STDERR_FILENO ? stderr_write(payload, sizeof payload)
        : file_write("out", 3, payload, sizeof payload);
    assert(result == expected);
    assert(calls == (error ? 3 : 4));
    assert(offset == (error ? 2 : sizeof payload));
    assert(closes == (fd < 0 ? 1 : 0));
    if (fd < 0) {
        char actual[sizeof payload + 1];
        int input = open("out", O_RDONLY);
        assert(input >= 0);
        assert(read(input, actual, sizeof actual) == (ssize_t)offset);
        assert(!memcmp(actual, payload, offset));
        assert(close(input) == 0);
    }
    scripted = 0;
}

static void check_positioned(int error, int expected) {
    const char original[] = "123456789";
    int fd = open("out", O_WRONLY | O_TRUNC);
    assert(fd >= 0 && write(fd, original, 9) == 9 && close(fd) == 0);
    offset = calls = closes = seek_calls = 0;
    scripted = 1;
    expected_fd = -1;
    write_error = error;
    close_error = error ? EACCES : 0;
    assert(write_at("out", 3, payload, sizeof payload, 2) == expected);
    assert(seek_calls == 2 && closes == 1);
    assert(calls == (error ? 3 : 4) && offset == (error ? 2 : sizeof payload));
    scripted = 0;
    char actual[10], wanted[10];
    memcpy(wanted, original, sizeof wanted);
    memcpy(wanted + 2, payload, offset);
    fd = open("out", O_RDONLY);
    assert(fd >= 0 && read(fd, actual, sizeof actual) == 9 && close(fd) == 0);
    assert(!memcmp(actual, wanted, 9));
}

static void check_sync(int directory, int error, int closing, int expected) {
    sync_error = error;
    close_error = closing;
    closes = sync_calls = 0;
    int result = directory ? sync_directory(".", 1) : sync_file("out", 3);
    assert(result == expected && sync_calls == 2 && closes == 1);
}

/* SPEC-1593：sink 打开即截断；写尽语义与 file_write 相同，但不在写入后关闭；close 恰好一次。 */
static void check_sink(int error, int expected) {
    int fd = open("out", O_WRONLY | O_TRUNC);
    assert(fd >= 0 && write(fd, "old", 3) == 3 && close(fd) == 0);
    int64_t sink = sink_open("out", 3, 0);
    assert(sink > STDERR_FILENO);
    struct stat info;
    assert(stat("out", &info) == 0 && info.st_size == 0);
    scripted = 1;
    expected_fd = -1;
    write_error = error;
    offset = calls = closes = 0;
    assert(sink_write(sink, payload, sizeof payload) == expected);
    assert(calls == (error ? 3 : 4) && offset == (error ? 2 : sizeof payload));
    assert(closes == 0);
    scripted = 0;
    /* 空输入不调用宿主（非脚本桩只接受单字节 'x'）。 */
    assert(sink_write(sink, payload, 0) == 0);
    close_error = 0;
    assert(file_close(sink) == 0 && closes == 1);
    char actual[sizeof payload + 1];
    fd = open("out", O_RDONLY);
    assert(fd >= 0 && read(fd, actual, sizeof actual) == (ssize_t)offset && close(fd) == 0);
    assert(!memcmp(actual, payload, offset));
}

static void check_sink_append_and_close(void) {
    int fd = open("out", O_WRONLY | O_TRUNC);
    assert(fd >= 0 && write(fd, payload, sizeof payload) == (ssize_t)sizeof payload && close(fd) == 0);
    int64_t sink = sink_open("out", 3, 1);
    assert(sink > STDERR_FILENO);
    /* 非脚本桩不落盘：直接写宿主描述符，确认追加模式从末尾写。 */
    assert(write((int)sink, "x", 1) == 1);
    write_error = 0;
    assert(sink_write(sink, "x", 1) == 0);
    write_error = -1;
    assert(sink_write(sink, "x", 1) == -5); /* 零进度 */
    write_error = EFBIG;
    assert(sink_write(sink, "x", 1) == -3);
    /* close 被中断时不重试（描述符数字可能已复用），返回 Other。 */
    close_error = EINTR;
    closes = 0;
    assert(file_close(sink) == -5 && closes == 1);
    char actual[16];
    fd = open("out", O_RDONLY);
    ssize_t n = read(fd, actual, sizeof actual);
    assert(fd >= 0 && n == (ssize_t)sizeof payload + 1 && actual[n - 1] == 'x' && close(fd) == 0);
    assert(sink_open("missing/out", 11, 0) == -1);
    assert(sink_open("missing/out", 11, 1) == -1);
}

int main(void) {
    alarm(10);
    assert(file_status(ENOENT) == -1);
    /* SPEC-1597：以下宿主原因各有独立的码，Koven 侧保持原分类。 */
    assert(file_status(ENOTDIR) == -14);
    assert(file_status(ELOOP) == -15);
    assert(file_status(ENAMETOOLONG) == -16);
    assert(file_status(EAGAIN) == -17);
    assert(file_status(EWOULDBLOCK) == -17);
    assert(file_status(EBADF) == -18);
    assert(file_status(EPERM) == -2);
    assert(file_status(EFBIG) == -3);
    assert(file_status(EDQUOT) == -3);
    /* STD-ERR：六项常见宿主原因独立编码，Koven 侧保持 Other 分类。 */
    assert(file_status(EISDIR) == -21);
    assert(file_status(ENOSPC) == -22);
    assert(file_status(EROFS) == -23);
    assert(file_status(EXDEV) == -24);
    assert(file_status(ENOTEMPTY) == -25);
    assert(file_status(EPIPE) == -26);
    assert(file_status(EIO) == -5);
    assert(file_status(-1) == -5);
    assert(file_status(0) == -2);
    write_error = ENOENT;
    assert(stdout_write("x", 1) == 3);
    write_error = ENOTDIR;
    assert(stderr_write("x", 1) == 3);
    write_error = EAGAIN;
    assert(stdout_write("x", 1) == 4);
    write_error = EBADF;
    assert(stderr_write("x", 1) == 5);
    check_progress(-1, 0, 0);
    check_progress(-1, ENOSPC, -22);
    check_progress(-1, EDQUOT, -3);
    check_progress(STDOUT_FILENO, 0, 0);
    check_progress(STDERR_FILENO, 0, 0);
    check_progress(STDOUT_FILENO, EIO, 3);
    check_progress(STDERR_FILENO, EACCES, 1);
    check_positioned(0, 0);
    check_positioned(ENOSPC, -22);
    check_positioned(EDQUOT, -3);
    write_error = -1;
    close_error = 0;
    closes = 0;
    assert(write_at("out", 3, "x", 1, 2) == -5 && closes == 1);
    /* A malformed host size cannot turn a bounded write into a huge extent. */
    negative_size = 1;
    closes = stat_calls = seek_calls = 0;
    assert(write_at("out", 3, "x", 1, 2) == -5);
    assert(closes == 1 && stat_calls == 2 && seek_calls == 0);
    negative_size = 0;
    for (int directory = 0; directory <= 1; directory++) {
        check_sync(directory, 0, 0, 0);
        check_sync(directory, EIO, EACCES, -5);
        check_sync(directory, 0, EACCES, -2);
        check_sync(directory, 0, EINTR, -5);
    }
    check_sink(0, 0);
    check_sink(ENOSPC, -22);
    check_sink(EDQUOT, -3);
    check_sink_append_and_close();
}
