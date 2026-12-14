// Linux wait4 includes the pre-exec RSS high-water mark. Fork from this small
// image so that Python's heap does not mask the program. Only the inner launch
// contributes to timing. The outer session remains the timeout kill target.
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 3) return 125;
    int fd = atoi(argv[1]);
    struct timespec start, end;
    if (clock_gettime(CLOCK_MONOTONIC, &start)) return 125;
    pid_t child = fork();
    if (child < 0) return 125;
    if (child == 0) {
        close(fd);
        execv(argv[2], argv + 2);
        perror("execv");
        _exit(127);
    }
    int status;
    struct rusage usage;
    while (wait4(child, &status, 0, &usage) < 0) {
        if (errno != EINTR) return 125;
    }
    if (clock_gettime(CLOCK_MONOTONIC, &end)) return 125;
    long long ns = (end.tv_sec - start.tv_sec) * 1000000000LL + end.tv_nsec - start.tv_nsec;
    long long us = (usage.ru_utime.tv_sec + usage.ru_stime.tv_sec) * 1000000LL
                 + usage.ru_utime.tv_usec + usage.ru_stime.tv_usec;
    return dprintf(fd, "%d %lld %lld %ld\n", status, ns, us, usage.ru_maxrss) < 0 ? 125 : 0;
}
