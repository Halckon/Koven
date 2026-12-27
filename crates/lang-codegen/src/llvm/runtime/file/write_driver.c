#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <unistd.h>

extern int file_write(const char *, size_t, const char *, size_t);
extern int stdout_write(const char *, size_t);
extern int stderr_write(const char *, size_t);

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

int main(void) {
    alarm(10);
    assert(file_status(ENOENT) == -1);
    assert(file_status(ENOTDIR) == -1);
    assert(file_status(EPERM) == -2);
    assert(file_status(EFBIG) == -3);
    assert(file_status(EDQUOT) == -3);
    assert(file_status(ENOSPC) == -5);
    assert(file_status(EIO) == -5);
    assert(file_status(-1) == -5);
    assert(file_status(0) == -2);
    write_error = ENOENT;
    assert(stdout_write("x", 1) == 3);
    write_error = ENOTDIR;
    assert(stderr_write("x", 1) == 3);
    check_progress(-1, 0, 0);
    check_progress(-1, ENOSPC, -5);
    check_progress(-1, EDQUOT, -3);
    check_progress(STDOUT_FILENO, 0, 0);
    check_progress(STDERR_FILENO, 0, 0);
    check_progress(STDOUT_FILENO, EIO, 3);
    check_progress(STDERR_FILENO, EACCES, 1);
}
