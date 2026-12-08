/* A preload library for the end-to-end clock test: the process it is
 * loaded into sees the wall clock moved by HEARTH_E2E_CLOCK_OFFSET
 * seconds. Only CLOCK_REALTIME is moved; timers and timeouts, which use
 * the monotonic clock, run as always.
 *
 *   cc -shared -fPIC -O2 -o clockshim.so clockshim.c -ldl
 *   LD_PRELOAD=./clockshim.so HEARTH_E2E_CLOCK_OFFSET=-94608000 hearth-sync run
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <time.h>

static long long offset_seconds(void) {
    const char *v = getenv("HEARTH_E2E_CLOCK_OFFSET");
    return v ? atoll(v) : 0;
}

int clock_gettime(clockid_t id, struct timespec *ts) {
    static int (*real)(clockid_t, struct timespec *);
    if (!real) {
        real = (int (*)(clockid_t, struct timespec *))dlsym(RTLD_NEXT, "clock_gettime");
    }
    int r = real(id, ts);
    if (r == 0 && id == CLOCK_REALTIME) {
        ts->tv_sec += offset_seconds();
    }
    return r;
}
