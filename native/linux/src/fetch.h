#pragma once

#include "corehandles.h"

#include <QCoreApplication>
#include <QMetaObject>

#include <functional>
#include <memory>
#include <utility>

// An item's file, wanted for as long as this lives. Make it on the GUI
// thread; it can go on any.
class Fetch
{
public:
    // `done` runs on the GUI thread once the status is no longer PV_PENDING,
    // unless it wasn't to begin with or the fetch is gone by then.
    Fetch(const CollectionHandle &collection, int index, pv_part part, std::function<void()> done)
        : m_done(std::make_shared<Done>())
    {
        m_done->run = std::move(done);
        m_done->self = m_done;
        if (index >= 0)
            m_fetch = pv_fetch_start(collection.get(), size_t(index), part, wake, m_done.get());
    }
    ~Fetch() { pv_fetch_release(m_fetch); }
    Fetch(const Fetch &) = delete;
    Fetch &operator=(const Fetch &) = delete;

    int status() const { return m_fetch ? pv_fetch_status(m_fetch) : PV_ERROR_NOT_FOUND; }
    bool pending() const { return status() == PV_PENDING; }
    bool ready() const { return status() == PV_OK; }
    // For the thumbnailer.
    const pv_fetch *get() const { return m_fetch; }
    // Or the address, for PV_PART_LINK.
    const char *path() const { return pv_fetch_path(m_fetch); }
    // The file for other apps, under its own name.
    const char *namedPath() const { return pv_fetch_named_path(m_fetch); }

private:
    struct Done
    {
        std::function<void()> run;
        std::weak_ptr<Done> self;
    };

    // On the core's thread. `ctx` outlives the fetch, which waits for this.
    static void wake(void *ctx)
    {
        QMetaObject::invokeMethod(
            qApp,
            [done = static_cast<Done *>(ctx)->self] {
                if (const auto still = done.lock())
                    still->run();
            },
            Qt::QueuedConnection);
    }

    std::shared_ptr<Done> m_done;
    pv_fetch *m_fetch = nullptr;
};
