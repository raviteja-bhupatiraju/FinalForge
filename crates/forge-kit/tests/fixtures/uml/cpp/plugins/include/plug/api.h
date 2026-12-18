#ifndef PLUG_API_H_
#define PLUG_API_H_

#include <map>
#include <memory>
#include <string>
#include <vector>
#include <functional>

#ifdef _MSC_VER
#define PLUG_EXPORT __declspec(dllexport)
#else
#define PLUG_EXPORT
#endif

namespace plug {

class Host;
class Plugin;
class Widget;
class Config;

enum class State { Created, Loaded, Active, Failed };

struct Version {
  int major = 0, minor = 0, patch = 0;
  bool operator<(const Version& o) const;
};

struct PluginInfo {
  std::string name;
  Version version;
  std::vector<std::string> deps;
  std::map<std::string, std::string> meta;
};

class PLUG_EXPORT Plugin {
 public:
  virtual ~Plugin();
  virtual const PluginInfo& info() const = 0;
  virtual bool init(Host& host) = 0;
  virtual void shutdown() noexcept = 0;
  State state() const { return state_; }

 protected:
  explicit Plugin(State s = State::Created) : state_(s) {}
  void setState(State s) { state_ = s; }

 private:
  State state_;
};

// Abstract factory.
class PLUG_EXPORT PluginFactory {
 public:
  virtual ~PluginFactory() = default;
  virtual std::unique_ptr<Plugin> createPlugin(const Config& cfg) const = 0;
  virtual std::unique_ptr<Widget> createWidget(Plugin& p) const = 0;
  virtual std::string kind() const = 0;
  static PluginFactory* forKind(const std::string& kind);
};

class PLUG_EXPORT Host {
 public:
  virtual ~Host() = default;
  virtual void log(const std::string& msg) = 0;
  virtual Config& config() = 0;
  virtual bool registerFactory(std::unique_ptr<PluginFactory> f) = 0;
};

class Config {
 public:
  std::string get(const std::string& key, const std::string& def = "") const;
  template <typename T> T as(const std::string& key) const;
  Config& set(const std::string& k, std::string v);

 private:
  std::map<std::string, std::string> values_;
  Config* parent_ = nullptr;
};

class Widget {
 public:
  Widget(Plugin* owner, std::string title) : owner_(owner), title_(std::move(title)) {}
  virtual ~Widget() {}
  virtual void paint() = 0;
  Plugin* owner() const { return owner_; }

 protected:
  Plugin* owner_;
  std::string title_;
  std::vector<std::shared_ptr<Widget>> kids_;
};

}  // namespace plug

extern "C" {
typedef struct plug_plugin_t plug_plugin_t;
typedef struct {
  const char* name;
  int (*init)(void* host);
  void (*shutdown)(void);
} plug_vtable_t;
PLUG_EXPORT plug_plugin_t* plug_create(const plug_vtable_t* vt);
}

#endif  // PLUG_API_H_
