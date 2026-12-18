package main

import (
	"reflect"
	"testing"

	"gotour/internal/tour"
	"gotour/lessons/lesson15_packages/geometry"
	"gotour/lessons/lesson15_packages/internal/ids"
)

func TestSequence(t *testing.T) {
	s := ids.NewSequence("x")
	if s.Next() != "x-1" || s.Next() != "x-2" {
		t.Error("ids.Sequence")
	}
}

func TestCentroid(t *testing.T) {
	tour.Exercise(t)
	sq := geometry.Polygon{{X: 0, Y: 0}, {X: 4, Y: 0}, {X: 4, Y: 4}, {X: 0, Y: 4}}
	if got := Centroid(sq); got != (geometry.Point{X: 2, Y: 2}) {
		t.Errorf("Centroid = %v", got)
	}
	if got := Centroid(nil); got != geometry.Origin {
		t.Errorf("Centroid(nil) = %v", got)
	}
}

func TestLongestSide(t *testing.T) {
	tour.Exercise(t)
	tri := geometry.Polygon{{X: 0, Y: 0}, {X: 3, Y: 0}, {X: 0, Y: 4}}
	if got := LongestSide(tri); got != 5 {
		t.Errorf("LongestSide = %v, want 5", got)
	}
}

func TestLabel(t *testing.T) {
	tour.Exercise(t)
	got := Label(ids.NewSequence("p"), geometry.Point{X: 1, Y: 2}, geometry.Point{X: 3, Y: 4})
	if want := []string{"p-1=(1, 2)", "p-2=(3, 4)"}; !reflect.DeepEqual(got, want) {
		t.Errorf("Label = %v, want %v", got, want)
	}
}
