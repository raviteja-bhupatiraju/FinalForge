#include "plug/manager.h"

namespace plug {

Plugin::~Plugin() {}
bool Version::operator<(const Version& o) const { return major < o.major; }
PluginFactory* PluginFactory::forKind(const std::string& kind) { return nullptr; }

class Manager::Impl {
 public:
  std::vector<std::string> order;
  int generation = 0;
};

Manager::Manager() : impl_(new Impl) {}
Manager::~Manager() = default;
void Manager::log(const std::string& msg) {}
bool Manager::registerFactory(std::unique_ptr<PluginFactory> f) { return true; }
bool Manager::loadAll() { return true; }
Plugin* Manager::find(const std::string& name) const { return nullptr; }

struct DynamicLoader::Handle { void* lib; };
DynamicLoader::DynamicLoader(std::string dir) : dir_(dir) {}
std::vector<PluginInfo> DynamicLoader::scan() { return {}; }
std::unique_ptr<Plugin> DynamicLoader::load(const PluginInfo& i, Host& h) { return nullptr; }

void StaticLoader::add(const std::string& name, Factory f) {}
std::vector<PluginInfo> StaticLoader::scan() { return {}; }
std::unique_ptr<Plugin> StaticLoader::load(const PluginInfo&, Host&) { return nullptr; }

std::string Config::get(const std::string& key, const std::string& def) const { return def; }
Config& Config::set(const std::string& k, std::string v) { return *this; }

}  // namespace plug
