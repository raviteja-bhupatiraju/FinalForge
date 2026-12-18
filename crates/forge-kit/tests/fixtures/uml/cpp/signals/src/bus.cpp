#include "sig/bus.h"

namespace sig {

Bus::Bus() {}
Bus::~Bus() {}
const char* Bus::className() const { return "Bus"; }
void Bus::subscribe(std::type_index t, std::shared_ptr<IHandler> h) {}
void Bus::post(std::unique_ptr<Event> e) {}
void Bus::dispatch() {}

void EventQueue::push(std::unique_ptr<Event> e) { q_.push_back(std::move(e)); }
bool EventQueue::empty() const { return q_.empty(); }

template <typename... Args>
Connection Signal<Args...>::connect(Callback cb) { return Connection(); }

void Connection::disconnect() {}
bool Connection::connected() const { return id_ != 0; }
void Subject::attach(Observer* o) { observers_.push_back(o); }

}  // namespace sig
