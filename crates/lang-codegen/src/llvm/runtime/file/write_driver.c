#include <assert.h>
#include <errno.h>
#include <unistd.h>

extern int file_write(const char *, size_t, const char *, size_t);
extern int stdout_write(const char *, size_t);
extern int stderr_write(const char *, size_t);

static int write_error;
static int closes;

ssize_t test_write(int fd, const void *bytes, size_t length) {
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
    errno = EACCES;
    return -1;
}

static int file_status(int error) {
    write_error = error;
    closes = 0;
    int status = file_write("out", 3, "x", 1);
    assert(closes == 1);
    return status;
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
}
