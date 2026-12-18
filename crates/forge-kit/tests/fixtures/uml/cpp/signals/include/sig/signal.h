#pragma once
#include <functional>
#include <memory>
#include <mutex>
#include <vector>
#include <unordered_map>
#include "config.h"

namespace sig {

class Connection;
class Slot;

using SlotId = unsigned long;

template <typename... Args>
class Signal {
 public:
  using Callback = std::function<void(Args...)>;

  Signal() = default;
  SIG_DISABLE_COPY(Signal)

  Connection connect(Callback cb);
  void emit(Args... args) const;
  std::size_t size() const { return slots_.size(); }

 private:
  struct Entry {
    SlotId id;
    Callback cb;
    bool once = false;
  };
  std::vector<Entry> slots_;
  mutable std::mutex mutex_;
  SlotId next_ = 1;
};

class SIG_API Connection {
 public:
  Connection() = default;
  Connection(std::weak_ptr<void> owner, SlotId id) : owner_(owner), id_(id) {}
  void disconnect();
  bool connected() const;

 private:
  std::weak_ptr<void> owner_;
  SlotId id_ = 0;
};

class SIG_API ScopedConnection final : public Connection {
 public:
  explicit ScopedConnection(Connection c) : Connection(c) {}
  ~ScopedConnection() { disconnect(); }
};

class SIG_API Object {
 public:
  Object();
  virtual ~Object();
  Object(const Object&) = delete;

  virtual const char* className() const = 0;
  Object* parent() const { return parent_; }
  void setParent(Object* p);
  const std::vector<std::unique_ptr<Object>>& children() const { return children_; }

 protected:
  virtual void onChildAdded(Object& child) {}

 private:
  Object* parent_ = nullptr;
  std::vector<std::unique_ptr<Object>> children_;
  std::unordered_map<std::string, std::shared_ptr<Connection>> connections_;
};

class SIG_API Observer {
 public:
  virtual ~Observer() = default;
  virtual void update(const class Subject& s) = 0;
};

class SIG_API Subject : public Object {
  Q_OBJECT
 public:
  void attach(Observer* o);
  void detach(Observer* o);
  void notify();
  const char* className() const override { return "Subject"; }

 signals:
  void changed();

 public slots:
  void reset();

 private:
  std::vector<Observer*> observers_;
  Signal<int, std::string> valueChanged_;
  std::shared_ptr<Connection> conn_;
};

}  // namespace sig
