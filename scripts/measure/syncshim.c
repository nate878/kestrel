/* Preloaded into each node by scripts/measure.py. Node 0 has a real drive to itself: SYNC_LOG
 * names a file its fsync and fdatasync times are appended to, in microseconds. The other nodes
 * keep their files in RAM: SYNC_TIMES names such a file, and each of their syncs lasts as long
 * as the next time in it, so every node behaves as if it had node 0's drive to itself. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>

#define MAX 200000
static int (*real_fsync)(int), (*real_fdatasync)(int);
static int log_fd = -1;
static unsigned times[MAX];
static size_t count;
static atomic_size_t next;

__attribute__((constructor)) static void start(void) {
    real_fsync = dlsym(RTLD_NEXT, "fsync");
    real_fdatasync = dlsym(RTLD_NEXT, "fdatasync");
    const char *log = getenv("SYNC_LOG"), *from = getenv("SYNC_TIMES");
    if (log) log_fd = open(log, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    if (from) {
        FILE *f = fopen(from, "re");
        if (!f) _exit(97);
        while (count < MAX && fscanf(f, "%u", &times[count]) == 1) count++;
        fclose(f);
        if (!count) _exit(98);
        next = (size_t)getpid() * 7919 % count;
    }
}

static int timed(int (*real)(int), int fd) {
    if (count) {
        unsigned us = times[atomic_fetch_add(&next, 1) % count];
        struct timespec d = {us / 1000000, (long)(us % 1000000) * 1000};
        nanosleep(&d, NULL);
        return real(fd);
    }
    struct timespec a, b;
    clock_gettime(CLOCK_MONOTONIC, &a);
    int r = real(fd);
    clock_gettime(CLOCK_MONOTONIC, &b);
    if (log_fd >= 0) {
        char line[24];
        long us = (b.tv_sec - a.tv_sec) * 1000000 + (b.tv_nsec - a.tv_nsec) / 1000;
        int n = snprintf(line, sizeof line, "%ld\n", us);
        if (write(log_fd, line, (size_t)n) < 0) log_fd = -1;
    }
    return r;
}

int fsync(int fd) { return timed(real_fsync, fd); }
int fdatasync(int fd) { return timed(real_fdatasync, fd); }
