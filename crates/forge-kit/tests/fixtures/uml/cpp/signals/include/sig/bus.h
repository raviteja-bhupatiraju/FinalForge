#pragma once
#include "signal.h"
#include <any>
#include <typeindex>
#include <queue>
#include <deque>
#include <map>

namespace sig {

struct Event {
  std::type_index type;
  std::any payload;
  int priority = 0;
  virtual ~Event() = default;
};

struct KeyEvent : Event {
  int key;
  bool shift;
};

struct MouseEvent : public Event {
  int x, y;
  enum Button { Left, Middle, Right } button;
};

class EventQueue {
 public:
  void push(std::unique_ptr<Event> e);
  std::unique_ptr<Event> pop();
  bool empty() const;
 private:
  std::deque<std::unique_ptr<Event>> q_;
};

class IHandler {
 public:
  virtual ~IHandler() {}
  virtual bool handle(Event& e) = 0;
};

class Bus : public Object, private EventQueue {
 public:
  Bus();
  ~Bus() override;
  const char* className() const override;
  void subscribe(std::type_index t, std::shared_ptr<IHandler> h);
  void post(std::unique_ptr<Event> e);
  void dispatch();
  template <typename E, typename... A>
  void emplace(A&&... a) { post(std::make_unique<E>(std::forward<A>(a)...)); }

  Signal<Event&> onEvent;
  Signal<> onIdle;

 private:
  std::map<std::type_index, std::vector<std::shared_ptr<IHandler>>> handlers_;
  std::priority_queue<int> prio_;
  IHandler* fallback_ = nullptr;
};

}  // namespace sig
