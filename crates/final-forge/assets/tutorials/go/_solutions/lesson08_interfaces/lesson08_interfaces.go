// Lesson 08: Interfaces and embedding.
//
// An interface is a set of method signatures. Any type that has those methods
// satisfies the interface - there is no "implements" keyword. This implicit
// typing lets the consumer of a value define the interface it needs, often
// with one or two methods (io.Reader, fmt.Stringer, error, sort.Interface).
//
//   - An interface value holds a concrete value and its type. A nil interface
//     has neither. Careful: an interface holding a nil *pointer* is not nil.
//   - The empty interface any (= interface{}) holds anything; use it sparingly.
//   - A type assertion x.(T) pulls the concrete value out (v, ok := x.(T) does
//     not panic); a type switch chooses by type.
//   - Embedding puts a type in a struct without a field name. Its fields and
//     methods are promoted to the outer type, so the outer type satisfies the
//     same interfaces. It is composition, not inheritance: the embedded value
//     does not know about the outer one. The outer type may define its own
//     method of the same name, which then wins.
//   - "Accept interfaces, return structs" keeps APIs flexible.
package main

import (
	"fmt"
	"math"
	"sort"
	"strings"
)

// Shape is satisfied by every type with Area and Perimeter.
type Shape interface {
	Area() float64
	Perimeter() float64
}

type Rect struct{ W, H float64 }
type Circle struct{ R float64 }

func (r Rect) Area() float64        { return r.W * r.H }
func (r Rect) Perimeter() float64   { return 2 * (r.W + r.H) }
func (c Circle) Area() float64      { return math.Pi * c.R * c.R }
func (c Circle) Perimeter() float64 { return 2 * math.Pi * c.R }
func (c Circle) String() string     { return fmt.Sprintf("Circle(r=%g)", c.R) }

func describe(s Shape) string {
	switch v := s.(type) {
	case Rect:
		return fmt.Sprintf("rectangle %gx%g", v.W, v.H)
	case Circle:
		return "circle of radius " + fmt.Sprint(v.R)
	}
	return "unknown shape"
}

// Embedding.
type Animal struct{ Name string }

func (a Animal) Speak() string    { return a.Name + " makes a sound" }
func (a Animal) Describe() string { return "animal " + a.Name }

type Dog struct {
	Animal // embedded: Name, Speak and Describe are promoted
	Breed  string
}

func (d Dog) Speak() string { return d.Name + " barks" } // overrides Speak, not Describe

type Speaker interface{ Speak() string }

func main() {
	fmt.Println("== implicit interfaces ==")
	shapes := []Shape{Rect{3, 4}, Circle{1}, Rect{1, 1}}
	for _, s := range shapes {
		fmt.Printf("%-18s area %.2f perimeter %.2f\n", describe(s), s.Area(), s.Perimeter())
	}
	sort.Slice(shapes, func(i, j int) bool { return shapes[i].Area() < shapes[j].Area() })
	fmt.Println(shapes) // Circle prints with its String method
	fmt.Println(strings.ToUpper(describe(shapes[0])))

	fmt.Println("== assertions ==")
	var x any = Circle{2}
	if c, ok := x.(Circle); ok {
		fmt.Println("a circle with r =", c.R)
	}
	if _, ok := x.(fmt.Stringer); ok {
		fmt.Println("and it is a Stringer")
	}
	_, isRect := x.(Rect)
	fmt.Println("is a Rect?", isRect)

	fmt.Println("== embedding ==")
	d := Dog{Animal{"Rex"}, "collie"}
	fmt.Println(d.Name, "|", d.Speak(), "|", d.Describe(), "|", d.Animal.Speak())
	var sp Speaker = d
	fmt.Println(sp.Speak())

	fmt.Println("== the nil trap ==")
	var c *Circle // nil pointer
	var s Shape = c
	fmt.Println(c == nil, s == nil) // true false: s holds (*Circle)(nil)

	fmt.Println("== exercises ==")
	fmt.Printf("TotalArea: %.2f\n", TotalArea([]Shape{Rect{2, 3}, Square{2}, Triangle{3, 4}}))
	fmt.Println("Largest:", Largest([]Shape{Rect{2, 3}, Square{3}, Triangle{3, 4}}))
	fmt.Println("Loud:", Loud{Dog{Animal{"Rex"}, "x"}}.Speak())
}

// ---- Exercises -----------------------------------------------------------------

// Square is a side by side shape. Its methods are the exercise.
type Square struct{ Side float64 }

// Area of a square.
//
// Exercise 1: give Square the methods of Shape.
func (s Square) Area() float64 {
	return s.Side * s.Side
}

// Perimeter of a square.
func (s Square) Perimeter() float64 {
	return 4 * s.Side
}

// Triangle is a right triangle with the two short sides A and B.
type Triangle struct{ A, B float64 }

func (t Triangle) Area() float64 {
	return t.A * t.B / 2
}

func (t Triangle) Perimeter() float64 {
	return t.A + t.B + math.Hypot(t.A, t.B)
}

// TotalArea adds up the areas of the shapes.
//
// Exercise 2: range over the interface values and call their methods.
func TotalArea(shapes []Shape) float64 {
	total := 0.0
	for _, s := range shapes {
		total += s.Area()
	}
	return total
}

// Largest describes the shape with the largest area in the form
// "TYPE with area N.N" (for example "Square with area 9.0"): the type name
// comes from %T without the "main." part. It returns "none" for no shapes.
//
// Exercise 3: fmt.Sprintf("%T", s) gives "main.Square".
func Largest(shapes []Shape) string {
	if len(shapes) == 0 {
		return "none"
	}
	best := shapes[0]
	for _, s := range shapes[1:] {
		if s.Area() > best.Area() {
			best = s
		}
	}
	return fmt.Sprintf("%s with area %.1f", strings.TrimPrefix(fmt.Sprintf("%T", best), "main."), best.Area())
}

// Loud embeds a Dog and changes how it speaks: Speak returns the dog's
// Speak text in upper case.
//
// Exercise 4: call the embedded method through its field name (l.Dog.Speak()).
type Loud struct{ Dog }

func (l Loud) Speak() string {
	return strings.ToUpper(l.Dog.Speak())
}
