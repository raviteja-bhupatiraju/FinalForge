package main

import (
	"math"
	"testing"

	"gotour/internal/tour"
)

func TestShapesAndEmbedding(t *testing.T) {
	var s Shape = Rect{3, 4}
	if s.Area() != 12 || describe(Circle{1}) != "circle of radius 1" {
		t.Error("shape basics")
	}
	d := Dog{Animal{"Rex"}, "x"}
	var sp Speaker = d
	if sp.Speak() != "Rex barks" || d.Describe() != "animal Rex" {
		t.Errorf("embedding: %q %q", sp.Speak(), d.Describe())
	}
}

func TestSquareAndTriangleAreShapes(t *testing.T) {
	tour.Exercise(t)
	var s Shape = Square{3}
	if s.Area() != 9 || s.Perimeter() != 12 {
		t.Errorf("Square{3}: area %v perimeter %v", s.Area(), s.Perimeter())
	}
	tr := Triangle{3, 4}
	if tr.Area() != 6 || math.Abs(tr.Perimeter()-12) > 1e-9 {
		t.Errorf("Triangle{3,4}: area %v perimeter %v", tr.Area(), tr.Perimeter())
	}
}

func TestTotalArea(t *testing.T) {
	tour.Exercise(t)
	got := TotalArea([]Shape{Rect{2, 3}, Square{2}, Triangle{3, 4}})
	if math.Abs(got-16) > 1e-9 {
		t.Errorf("TotalArea = %v, want 16", got)
	}
	if TotalArea(nil) != 0 {
		t.Error("TotalArea(nil) must be 0")
	}
}

func TestLargest(t *testing.T) {
	tour.Exercise(t)
	if got := Largest([]Shape{Rect{2, 3}, Square{3}, Triangle{3, 4}}); got != "Square with area 9.0" {
		t.Errorf("Largest = %q", got)
	}
	if got := Largest(nil); got != "none" {
		t.Errorf("Largest(nil) = %q", got)
	}
}

func TestLoud(t *testing.T) {
	tour.Exercise(t)
	if got := (Loud{Dog{Animal{"Rex"}, "x"}}).Speak(); got != "REX BARKS" {
		t.Errorf("Loud.Speak = %q", got)
	}
}
