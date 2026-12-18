// Package geometry is a small package of lesson 15.
//
// The package clause names the package; the folder name is by convention the
// same. Other packages import it by its import path: the module path from
// go.mod plus the folder ("gotour/lessons/lesson15_packages/geometry").
package geometry

import (
	"fmt"
	"math"
)

// Point is exported (upper case): other packages can use it and its fields.
type Point struct {
	X, Y float64
}

// Origin is an exported variable.
var Origin = Point{}

// registered is private to the package: no other package can see it.
var registered []string

// init runs when the package is first imported, before main. A package can
// have several init functions.
func init() {
	registered = append(registered, "geometry")
}

// Registered lists what the package registered in init.
func Registered() []string { return registered }

// Distance between two points.
func Distance(a, b Point) float64 {
	return math.Hypot(a.X-b.X, a.Y-b.Y)
}

// String makes a Point print as (x, y).
func (p Point) String() string { return fmt.Sprintf("(%g, %g)", p.X, p.Y) }

// Polygon is a closed shape given by its corners.
type Polygon []Point

// Perimeter adds up the sides, closing the shape.
func (pg Polygon) Perimeter() float64 {
	total := 0.0
	for i, p := range pg {
		total += Distance(p, pg[(i+1)%len(pg)])
	}
	return total
}

// helper is private: it can be used inside the package only.
func helper() string { return "private" }
