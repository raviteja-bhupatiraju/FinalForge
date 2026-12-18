package geometry

import (
	"testing"

	// The import only defines the -tryexercises flag that Check Lesson passes
	// to every package of the lesson.
	_ "gotour/internal/tour"
)

// A test file in the same package (package geometry) can reach private names.
func TestHelperIsPrivateButTestable(t *testing.T) {
	if helper() != "private" {
		t.Error("helper")
	}
}

func TestDistanceAndPerimeter(t *testing.T) {
	if got := Distance(Point{0, 0}, Point{3, 4}); got != 5 {
		t.Errorf("Distance = %v", got)
	}
	square := Polygon{{0, 0}, {2, 0}, {2, 2}, {0, 2}}
	if got := square.Perimeter(); got != 8 {
		t.Errorf("Perimeter = %v", got)
	}
}

func TestInitRan(t *testing.T) {
	if len(Registered()) != 1 || Registered()[0] != "geometry" {
		t.Errorf("Registered = %v", Registered())
	}
}
