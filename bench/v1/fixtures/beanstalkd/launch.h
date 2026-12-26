// Substitute only for the in-process server launch. Keep ct's own process
// cleanup, request bytes, socket reads and assertions.
static int external_drain;

static int launch_external(const char *exe, const char *unix_path) {
    int fds[2], port = 0;
    char size_arg[32];
    if (pipe(fds)) exit(1);
    snprintf(size_arg, sizeof(size_arg), "%zu", job_data_size_limit);
    srvpid = fork();
    if (srvpid < 0) exit(1);
    if (srvpid == 0) {
        close(fds[0]);
        if (dup2(fds[1], STDOUT_FILENO) < 0) _exit(1);
        close(fds[1]);
        if (unix_path) {
            const char *python = getenv("PYTHON");
            execl(python, python, getenv("KOVEN_UNIX"), exe, unix_path, size_arg, (char *)NULL);
            _exit(1);
        }
        if (srv.wal.use) {
            char bytes[32], pattern[4] = {0};
            snprintf(bytes, sizeof(bytes), "%d", srv.wal.filesize);
            // Preserve the upstream fault schedule rather than selecting
            // failures by test name, job number, or expected reply.
            if (falloc == &wrapfalloc) {
                for (int i = 0; i < 3; ++i) pattern[i] = '0' + fallocpat[i];
            }
            execl(exe, exe, "jobs", "--serve", size_arg, "--wal", srv.wal.dir, bytes,
                  pattern, (char *)NULL);
            _exit(1);
        }
        execl(exe, exe, "jobs", "--serve", size_arg,
              external_drain ? "--drain" : NULL, (char *)NULL);
        _exit(1);
    }
    close(fds[1]);
    atexit(kill_srvpid);
    FILE *address = fdopen(fds[0], "r");
    if (!address || fscanf(address, "%d", &port) != 1 ||
        port < 1 || port > 65535) exit(1);
    fclose(address);
    return port;
}
