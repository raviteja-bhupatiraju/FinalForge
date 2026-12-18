#pragma once
#include <memory>
#include <string>
#include <vector>
#include <map>
#include "export.h"
#include "style.h"

namespace kit {

class Canvas;            // forward declaration: not a type of its own
struct Point;

struct Point {
  double x = 0;
  double y = 0;
};

class IDrawable {
 public:
  virtual ~IDrawable() = default;
  virtual void draw(Canvas& canvas) const = 0;
};

class ISerializable {
 public:
  virtual std::string toJson() const = 0;
  virtual ~ISerializable() {}
};

class EXPORT Shape : public IDrawable, protected ISerializable {
  Q_OBJECT
 public:
  Shape(std::string name, Point origin);
  ~Shape() override;
  virtual double area() const = 0;
  double perimeter() const;
  static int count();
  static const int kMax = 10;
  Shape& operator=(const Shape& other);
  bool operator==(const Shape& other) const;
  friend class Canvas;
  friend std::ostream& operator<<(std::ostream& os, const Shape& s);

  enum class Kind { Circle, Rect, Poly };
  struct Handle {
    int id;
    Shape* owner;
  };

 protected:
  std::string name_;
  Point origin_;
  Style* style_;
  std::vector<Point*> points_;
  std::unique_ptr<Handle> handle_;
  std::shared_ptr<Canvas> canvas_;
  std::map<std::string, Shape*> children_;
  std::weak_ptr<Shape> parent_;

 private:
  static int counter_;
  mutable double cache_;
  Kind kind_;
};

template <typename T, int N = 4>
class Buffer {
 public:
  void push(const T& v);
  T& at(int i);
  T data_[N];
  std::vector<T> overflow_;
};

template <typename T>
class Buffer<T*, 0> {
 public:
  T** raw;
};

template <typename... Ts>
class Tuple : public Buffer<int>, virtual public IDrawable {};

class Circle final : public Shape {
 public:
  Circle(double r);
  double area() const override;
  void draw(Canvas& canvas) const override;
  std::string toJson() const override;
  double radius() const { return r_; }
 private:
  double r_;
};

class Diamond1 : public virtual Shape {};
class Diamond2 : public virtual Shape {};
class Diamond : public Diamond1, public Diamond2, private Buffer<Point> {};

using ShapePtr = std::shared_ptr<Shape>;
typedef std::vector<ShapePtr> ShapeList;
typedef struct Legacy {
  int a;
  void (*callback)(int, void*);
  char name[32];
} Legacy_t;

union Value {
  int i;
  float f;
  Point* p;
};

}  // namespace kit
