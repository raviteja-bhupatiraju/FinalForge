#pragma once
#include "shape.h"
#include <vector>

namespace kit {

class Canvas {
 public:
  void add(std::shared_ptr<Shape> s);
  void render(const Shape& s, Style* st);
  Shape* find(const std::string& name) const;
  Circle make_circle();
 private:
  std::vector<std::shared_ptr<Shape>> shapes_;
  Shape* selected_;
  Style style_;
  std::vector<IDrawable*> overlays_;
};

}  // namespace kit
