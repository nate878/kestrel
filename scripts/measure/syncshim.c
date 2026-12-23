/* Preloaded into each node by scripts/measure.py. It times every durable operation: fsync (which
 * Commonware uses to create a file: its directories, then its header), fdatasync, and a write with
 * RWF_DSYNC, which Commonware uses for small appends and metadata.
 * - SYNC_LOG (node 0, with a real drive to itself): a file the times are appended to, in
 *   microseconds.
 * - SYNC_TIMES (nodes with their files in RAM): such a file. Each operation lasts as long as the
 *   next time in it, so every node behaves as if it had node 0's drive to itself.
 * - SYNC_TRACE: a file that gets a line an operation: when it began (microseconds since the Unix
 *   epoch), how long it took, its kind and its partition.
 * - SYNC_FREE: starts of "kind partition", split by commas, whose operations take no time from
 *   SYNC_TIMES: what a payment gains without them. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>

#define MAX 200000
#define LABEL 320
static int (*real_fsync)(int), (*real_fdatasync)(int);
static ssize_t (*real_pwritev2)(int, const struct iovec *, int, off_t, int);
static int log_fd = -1, trace_fd = -1;
static unsigned times[MAX];
static size_t count;
static atomic_size_t next;
static char *unpaid[33];

/* A durable write's arguments. */
struct write {
    const struct iovec *iov;
    int iovcnt;
    off_t offset;
    int flags;
};

__attribute__((constructor)) static void start(void) {
    real_fsync = dlsym(RTLD_NEXT, "fsync");
    real_fdatasync = dlsym(RTLD_NEXT, "fdatasync");
    real_pwritev2 = dlsym(RTLD_NEXT, "pwritev2");
    const char *log = getenv("SYNC_LOG"), *from = getenv("SYNC_TIMES");
    const char *trace = getenv("SYNC_TRACE"), *without = getenv("SYNC_FREE");
    if (log) log_fd = open(log, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    if (trace) trace_fd = open(trace, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    if (without && *without) {
        char *rest = strdup(without);
        for (size_t i = 0; rest; i++) {
            if (i == 32) _exit(96);
            unpaid[i] = strsep(&rest, ",");
        }
    }
    if (from) {
        FILE *f = fopen(from, "re");
        if (!f) _exit(97);
        while (count < MAX && fscanf(f, "%u", &times[count]) == 1) count++;
        fclose(f);
        if (!count) _exit(98);
        next = (size_t)getpid() * 7919 % count;
    }
}

/* "kind partition". Creating a file syncs its partition's directory, then the storage directory
 * on the same thread: that one counts for the same partition. */
static void name(char *label, const char *kind, int fd) {
    static __thread char created[LABEL / 2];
    char link[32], path[PATH_MAX];
    struct stat st;
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, path, sizeof path - 1);
    path[n > 0 ? n : 0] = 0;
    char *last = strrchr(path, '/'), *partition = last ? last + 1 : path;
    if (fstat(fd, &st) == 0 && S_ISDIR(st.st_mode)) {
        if (!strncmp(partition, "node-", 5)) partition = created;
        else snprintf(created, sizeof created, "%.150s", partition);
        kind = "directory";
    } else if (last) {
        *last = 0;
        last = strrchr(path, '/');
        partition = last ? last + 1 : path;
    }
    snprintf(label, LABEL, "%s %.200s", kind, partition);
}

static int delayed(const char *label) {
    for (char **p = unpaid; *p; p++)
        if (!strncmp(label, *p, strlen(*p))) return 0;
    return count > 0;
}

static ssize_t timed(const char *kind, int (*real)(int), const struct write *w, int fd) {
    char label[LABEL] = "", line[LABEL + 48];
    if (trace_fd >= 0 || *unpaid) name(label, kind, fd);
    struct timespec wall, a, b;
    clock_gettime(CLOCK_REALTIME, &wall);
    clock_gettime(CLOCK_MONOTONIC, &a);
    if (delayed(label)) {
        unsigned us = times[atomic_fetch_add(&next, 1) % count];
        struct timespec d = {us / 1000000, (long)(us % 1000000) * 1000};
        nanosleep(&d, NULL);
    }
    ssize_t r = w ? real_pwritev2(fd, w->iov, w->iovcnt, w->offset, w->flags) : real(fd);
    int failed = errno;
    clock_gettime(CLOCK_MONOTONIC, &b);
    long us = (b.tv_sec - a.tv_sec) * 1000000 + (b.tv_nsec - a.tv_nsec) / 1000;
    if (log_fd >= 0) {
        int n = snprintf(line, sizeof line, "%ld\n", us);
        if (write(log_fd, line, (size_t)n) < 0) log_fd = -1;
    }
    if (trace_fd >= 0) {
        long long at = (long long)wall.tv_sec * 1000000 + wall.tv_nsec / 1000;
        int n = snprintf(line, sizeof line, "%lld %ld %s\n", at, us, label);
        if (write(trace_fd, line, (size_t)n) < 0) trace_fd = -1;
    }
    errno = failed;
    return r;
}

int fsync(int fd) { return (int)timed("header", real_fsync, NULL, fd); }
int fdatasync(int fd) { return (int)timed("data", real_fdatasync, NULL, fd); }

ssize_t pwritev2(int fd, const struct iovec *iov, int iovcnt, off_t offset, int flags) {
    if (!(flags & (RWF_DSYNC | RWF_SYNC))) return real_pwritev2(fd, iov, iovcnt, offset, flags);
    struct write w = {iov, iovcnt, offset, flags};
    return timed("write", NULL, &w, fd);
}

ssize_t pwritev64v2(int fd, const struct iovec *iov, int iovcnt, off_t offset, int flags) {
    return pwritev2(fd, iov, iovcnt, offset, flags);
}
