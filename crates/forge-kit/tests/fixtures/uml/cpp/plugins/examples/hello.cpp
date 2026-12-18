#include "plug/api.h"

namespace {

class HelloPlugin : public plug::Plugin {
 public:
  HelloPlugin() : plug::Plugin(plug::State::Loaded) {}
  const plug::PluginInfo& info() const override { return info_; }
  bool init(plug::Host& host) override { host.log("hi"); return true; }
  void shutdown() noexcept override {}
 private:
  plug::PluginInfo info_;
};

class HelloWidget : public plug::Widget {
 public:
  using plug::Widget::Widget;
  void paint() override {}
};

class HelloFactory : public plug::PluginFactory {
 public:
  std::unique_ptr<plug::Plugin> createPlugin(const plug::Config&) const override {
    return std::make_unique<HelloPlugin>();
  }
  std::unique_ptr<plug::Widget> createWidget(plug::Plugin& p) const override {
    return std::make_unique<HelloWidget>(&p, "hello");
  }
  std::string kind() const override { return "hello"; }
};

}  // namespace
