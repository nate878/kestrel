/* Preloaded into each node by scripts/measure.py. It times every durable operation Commonware
 * makes while running, by kind: "directory" and "root" (making or deleting a file syncs its
 * partition's directory; making one then syncs the storage directory), "header" (a new file's),
 * "data" (fdatasync) and "write" (a write with RWF_DSYNC, for small appends and metadata).
 * - SYNC_TRACE: a file that gets a line an operation: when it began (microseconds since the Unix
 *   epoch), how long it took (microseconds), its kind and its partition.
 * - SYNC_TIMES (nodes with their files in RAM): lines of "microseconds kind". Each operation lasts
 *   as long as the next time of its kind, from SYNC_START (0 to 999, thousandths of the file) on,
 *   so every node behaves as if it had the recorded drive to itself.
 * - SYNC_PLAN: "kind partition=N" items split by commas, for operations whose label starts so.
 *   N = 0: no time from SYNC_TIMES, as if nothing waited for them. N > 1: the longest of N times,
 *   as if N were waited for at once. The first match counts. */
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
#define KINDS 5
#define PLANS 32
static int (*real_fsync)(int), (*real_fdatasync)(int);
static ssize_t (*real_pwritev2)(int, const struct iovec *, int, off_t, int);
static int trace_fd = -1;
static const char *const kinds[KINDS] = {"directory", "root", "header", "data", "write"};
static struct { unsigned *times; size_t count; atomic_size_t next; } pools[KINDS];
static struct { char *start; unsigned waits; } plans[PLANS];
static size_t planned;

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
    const char *from = getenv("SYNC_TIMES"), *trace = getenv("SYNC_TRACE");
    const char *plan = getenv("SYNC_PLAN"), *begin = getenv("SYNC_START");
    if (trace) {
        trace_fd = open(trace, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
        if (trace_fd < 0) _exit(95);
    }
    if (plan && *plan) {
        char *rest = strdup(plan), *item;
        while ((item = strsep(&rest, ","))) {
            char *n = strchr(item, '=');
            size_t digits = n ? strspn(n + 1, "0123456789") : 0;
            if (planned == PLANS || n == item || digits < 1 || digits > 2 || n[1 + digits]) _exit(96);
            *n = 0;
            plans[planned].start = item;
            plans[planned++].waits = (unsigned)atoi(n + 1);
        }
    }
    if (from) {
        FILE *f = fopen(from, "re");
        if (!f) _exit(97);
        char line[64], kind[16], end;
        while (fgets(line, sizeof line, f)) {
            unsigned us;
            size_t k = 0;
            /* A whole line, of at most 99 seconds. */
            size_t digits = strspn(line, "0123456789");
            if (digits < 1 || digits > 8 || sscanf(line, "%8u %15s%c", &us, kind, &end) != 3 || end != '\n')
                _exit(98);
            while (k < KINDS && strcmp(kind, kinds[k])) k++;
            if (k == KINDS || pools[k].count == MAX) _exit(98);
            if (!pools[k].times && !(pools[k].times = malloc(MAX * sizeof us))) _exit(98);
            pools[k].times[pools[k].count++] = us;
        }
        if (ferror(f)) _exit(98);
        fclose(f);
        for (size_t k = 0; k < KINDS; k++) {
            if (!pools[k].count) _exit(98);
            pools[k].next = pools[k].count * (size_t)(begin ? atoi(begin) : 0) / 1000;
        }
    }
}

/* Writes "kind partition" to `label` and returns the kind. The storage directory is synced on the
 * same thread as the new file's partition, so it counts for that partition. */
static size_t name(char *label, size_t kind, int fd) {
    static __thread char created[LABEL / 2];
    char link[32], path[PATH_MAX];
    struct stat st;
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, path, sizeof path - 1);
    path[n > 0 ? n : 0] = 0;
    char *last = strrchr(path, '/'), *partition = last ? last + 1 : path;
    if (fstat(fd, &st) == 0 && S_ISDIR(st.st_mode)) {
        kind = strncmp(partition, "node-", 5) ? 0 : 1;
        if (kind) partition = created;
        else snprintf(created, sizeof created, "%.150s", partition);
    } else if (last) {
        *last = 0;
        last = strrchr(path, '/');
        partition = last ? last + 1 : path;
    }
    snprintf(label, LABEL, "%s %.200s", kinds[kind], partition);
    return kind;
}

/* How long the operation lasts, in microseconds. */
static unsigned wait_for(const char *label, size_t kind) {
    unsigned waits = 1, longest = 0;
    for (size_t i = 0; i < planned; i++)
        if (!strncmp(label, plans[i].start, strlen(plans[i].start))) {
            waits = plans[i].waits;
            break;
        }
    while (pools[kind].count && waits--) {
        unsigned us = pools[kind].times[atomic_fetch_add(&pools[kind].next, 1) % pools[kind].count];
        if (us > longest) longest = us;
    }
    return longest;
}

static ssize_t timed(size_t kind, int (*real)(int), const struct write *w, int fd) {
    char label[LABEL], line[LABEL + 48];
    kind = name(label, kind, fd);
    struct timespec wall, a, b;
    clock_gettime(CLOCK_REALTIME, &wall);
    clock_gettime(CLOCK_MONOTONIC, &a);
    if (pools[kind].count) {
        unsigned us = wait_for(label, kind);
        struct timespec d = {us / 1000000, (long)(us % 1000000) * 1000};
        nanosleep(&d, NULL);
    }
    ssize_t r = w ? real_pwritev2(fd, w->iov, w->iovcnt, w->offset, w->flags) : real(fd);
    int failed = errno;
    clock_gettime(CLOCK_MONOTONIC, &b);
    long us = (b.tv_sec - a.tv_sec) * 1000000 + (b.tv_nsec - a.tv_nsec) / 1000;
    if (trace_fd >= 0) {
        long long at = (long long)wall.tv_sec * 1000000 + wall.tv_nsec / 1000;
        int n = snprintf(line, sizeof line, "%lld %ld %s\n", at, us, label);
        /* A trace with gaps is no measurement. */
        if (write(trace_fd, line, (size_t)n) != n) _exit(94);
    }
    errno = failed;
    return r;
}

int fsync(int fd) { return (int)timed(2, real_fsync, NULL, fd); }
int fdatasync(int fd) { return (int)timed(3, real_fdatasync, NULL, fd); }

ssize_t pwritev2(int fd, const struct iovec *iov, int iovcnt, off_t offset, int flags) {
    if (!(flags & (RWF_DSYNC | RWF_SYNC))) return real_pwritev2(fd, iov, iovcnt, offset, flags);
    struct write w = {iov, iovcnt, offset, flags};
    return timed(4, NULL, &w, fd);
}

ssize_t pwritev64v2(int fd, const struct iovec *iov, int iovcnt, off_t offset, int flags) {
    return pwritev2(fd, iov, iovcnt, offset, flags);
}
