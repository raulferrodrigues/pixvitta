#pragma once

#include <QByteArray>
#include <QList>

#include <functional>

// The passwords that Chrome and its relatives encrypt their cookies with, from
// the desktop's keyring. Waits for the keyring, and for the user if it has to
// be unlocked, so call it from a worker thread. Empty if there are none, the
// user says no, or `cancelled` becomes true meanwhile.
QList<QByteArray> browserPasswords(const std::function<bool()> &cancelled);
