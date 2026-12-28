// Linux link-time probe for bench_compiler_scaling.py. Time the outer
// parMap calls of the first participant only. Nested calls (including
// work stolen by another thread) are already inside the outer interval.
#define _GNU_SOURCE
#include <inttypes.h>
#include <stdatomic.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

int64_t __real_cinch_par_map_array(int64_t f, int64_t arr, int64_t cls);

static _Atomic long initiator;
static _Thread_local int inside;
static int64_t calls, wall_ns, cpu_ns;

static int64_t now_ns(clockid_t id) {
    struct timespec ts;
    clock_gettime(id, &ts);
    return ts.tv_sec * INT64_C(1000000000) + ts.tv_nsec;
}

int64_t __wrap_cinch_par_map_array(int64_t f, int64_t arr, int64_t cls) {
    if (inside)
        return __real_cinch_par_map_array(f, arr, cls);
    long tid = syscall(SYS_gettid);
    long unset = 0;
    if (atomic_load(&initiator) != tid &&
        !atomic_compare_exchange_strong(&initiator, &unset, tid))
        return __real_cinch_par_map_array(f, arr, cls);

    inside = 1;
    int64_t begin = now_ns(CLOCK_MONOTONIC);
    int64_t cpu = now_ns(CLOCK_PROCESS_CPUTIME_ID);
    int64_t result = __real_cinch_par_map_array(f, arr, cls);
    cpu_ns += now_ns(CLOCK_PROCESS_CPUTIME_ID) - cpu;
    wall_ns += now_ns(CLOCK_MONOTONIC) - begin;
    calls++;
    inside = 0;
    return result;
}

__attribute__((destructor)) static void report_maps(void) {
    fprintf(stderr, "cinch-maps: %" PRId64 " %" PRId64 " %" PRId64 "\n",
            calls, wall_ns, cpu_ns);
}
