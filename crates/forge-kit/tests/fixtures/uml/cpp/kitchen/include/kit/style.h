#ifndef KIT_STYLE_H
#define KIT_STYLE_H
#include <string>

namespace kit {
namespace detail {
struct Color { unsigned char r, g, b; };
inline namespace v2 {
class Palette {
 public:
  Color base;
  Color accent;
};
}  // namespace v2
}  // namespace detail

enum Align { Left, Center = 5, Right };

class Style {
 public:
  Style();
  detail::Color fg;
  detail::Palette* palette;
  Align align;
  std::string font;
};

namespace {
struct Hidden { int x; };
}
}  // namespace kit
#endif
