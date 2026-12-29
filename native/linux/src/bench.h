#pragma once

// Timing points for native/bench. They do nothing unless the app is built
// with -DPIXVITTA_BENCH=ON, and then write one line each to the file in
// $PIXVITTA_BENCH_LOG: nanoseconds, event, role, index. Never a file's name.

#ifdef PIXVITTA_BENCH
#include <cstdio>
#include <cstdlib>
#include <ctime>
#include <fcntl.h>
#include <unistd.h>
#endif

namespace Bench {

#ifdef PIXVITTA_BENCH

// From any thread. One write per line, so lines are never mixed.
inline void mark(const char *event, const char *role = "-", int index = -1)
{
    static const int file = [] {
        const char *path = getenv("PIXVITTA_BENCH_LOG");
        return path ? open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600) : -1;
    }();
    if (file < 0)
        return;
    timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    char line[96];
    const int length = snprintf(line, sizeof line, "%lld %s %s %d\n", now.tv_sec * 1000000000LL + now.tv_nsec,
                                event, role, index);
    [[maybe_unused]] const ssize_t written = write(file, line, size_t(length));
}

// Marks a job's start, and its end: "done", or "wasted" when nobody wants
// the result by then.
template<typename Wanted>
class Work
{
public:
    Work(const char *role, int index, Wanted wanted)
        : m_role(role)
        , m_index(index)
        , m_wanted(wanted)
    {
        mark("start", m_role, m_index);
    }
    ~Work() { mark(m_wanted() ? "done" : "wasted", m_role, m_index); }
    Work(const Work &) = delete;
    Work &operator=(const Work &) = delete;

private:
    const char *m_role;
    int m_index;
    Wanted m_wanted;
};

#else

inline void mark(const char *, const char * = "", int = 0) {}

template<typename Wanted>
class Work
{
public:
    Work(const char *, int, Wanted) {}
    ~Work() {}
};

#endif

} // namespace Bench
