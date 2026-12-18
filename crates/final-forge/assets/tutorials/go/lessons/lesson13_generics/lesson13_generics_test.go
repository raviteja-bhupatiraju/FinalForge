package main

import (
	"reflect"
	"slices"
	"testing"

	"gotour/internal/tour"
)

func TestGenericHelpersFromTheLesson(t *testing.T) {
	if Sum([]MyInt{1, 2}) != 3 || MaxOf("a", "b") != "b" {
		t.Error("Sum / MaxOf")
	}
	if got := Map([]int{1, 2}, func(n int) int { return n * 10 }); !reflect.DeepEqual(got, []int{10, 20}) {
		t.Errorf("Map = %v", got)
	}
	if (Pair[string, int]{"a", 1}).String() != "a=1" {
		t.Error("Pair.String")
	}
}

func TestFilter(t *testing.T) {
	tour.Exercise(t)
	got := Filter([]string{"go", "rust", "c", "zig"}, func(s string) bool { return len(s) > 2 })
	if !reflect.DeepEqual(got, []string{"rust", "zig"}) {
		t.Errorf("Filter = %v", got)
	}
}

func TestReduce(t *testing.T) {
	tour.Exercise(t)
	if got := Reduce([]int{1, 2, 3, 4}, 0, func(a, n int) int { return a + n }); got != 10 {
		t.Errorf("Reduce sum = %d", got)
	}
	if got := Reduce([]string{"a", "bb"}, 0, func(a int, s string) int { return a + len(s) }); got != 3 {
		t.Errorf("Reduce into another type = %d", got)
	}
}

func TestKeys(t *testing.T) {
	tour.Exercise(t)
	got := Keys(map[string]int{"x": 1, "y": 2, "z": 3})
	slices.Sort(got)
	if !reflect.DeepEqual(got, []string{"x", "y", "z"}) {
		t.Errorf("Keys = %v", got)
	}
}

func TestIndex(t *testing.T) {
	tour.Exercise(t)
	if Index([]string{"a", "b", "c"}, "c") != 2 || Index([]int{1, 2}, 5) != -1 || Index([]int(nil), 1) != -1 {
		t.Error("Index")
	}
}

func TestStack(t *testing.T) {
	tour.Exercise(t)
	var s Stack[int]
	if _, ok := s.Pop(); ok {
		t.Error("Pop on empty must give ok = false")
	}
	s.Push(1)
	s.Push(2)
	if v, ok := s.Pop(); v != 2 || !ok || s.Len() != 1 {
		t.Errorf("Pop = %d %v, Len = %d", v, ok, s.Len())
	}
}
