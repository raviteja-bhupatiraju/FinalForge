#include "kit/shape.h"
#include "kit/canvas.h"

namespace kit {

int Shape::counter_ = 0;

Shape::Shape(std::string name, Point origin) : name_(name), origin_(origin) {}
Shape::~Shape() {}

double Shape::perimeter() const { return 0; }
int Shape::count() { return counter_; }
Shape& Shape::operator=(const Shape& other) { return *this; }

Circle::Circle(double r) : Shape("circle", Point{}), r_(r) {}
double Circle::area() const { return 3.14 * r_ * r_; }
void Circle::draw(Canvas& canvas) const {}
std::string Circle::toJson() const { return "{}"; }

template <typename T, int N>
void Buffer<T, N>::push(const T& v) {}

}  // namespace kit
