#pragma once
#include "api.h"
#include <mutex>
#include <set>

namespace plug {

class Loader {
 public:
  virtual ~Loader() = default;
  virtual std::vector<PluginInfo> scan() = 0;
  virtual std::unique_ptr<Plugin> load(const PluginInfo&, Host&) = 0;
};

class DynamicLoader : public Loader {
 public:
  explicit DynamicLoader(std::string dir);
  std::vector<PluginInfo> scan() override;
  std::unique_ptr<Plugin> load(const PluginInfo& i, Host& h) override;
 private:
  struct Handle;
  std::string dir_;
  std::map<std::string, std::unique_ptr<Handle>> handles_;
};

class StaticLoader final : public Loader {
 public:
  using Factory = std::function<std::unique_ptr<Plugin>()>;
  void add(const std::string& name, Factory f);
  std::vector<PluginInfo> scan() override;
  std::unique_ptr<Plugin> load(const PluginInfo&, Host&) override;
 private:
  std::map<std::string, Factory> factories_;
};

class Manager : public Host {
 public:
  Manager();
  ~Manager() override;
  void log(const std::string& msg) override;
  Config& config() override { return cfg_; }
  bool registerFactory(std::unique_ptr<PluginFactory> f) override;
  bool loadAll();
  Plugin* find(const std::string& name) const;

 private:
  Config cfg_;
  std::vector<std::unique_ptr<Loader>> loaders_;
  std::map<std::string, std::unique_ptr<Plugin>> plugins_;
  std::map<std::string, std::unique_ptr<PluginFactory>> factories_;
  std::set<std::string> failed_;
  mutable std::mutex mu_;
  class Impl;
  std::unique_ptr<Impl> impl_;
};

}  // namespace plug
