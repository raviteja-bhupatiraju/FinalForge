package main

import (
	"reflect"
	"testing"

	"gotour/internal/tour"
)

func TestFormatCounts(t *testing.T) {
	if got := FormatCounts(map[string]int{"b": 2, "a": 1}); got != "a:1 b:2" {
		t.Errorf("got %q", got)
	}
}

func TestReverse(t *testing.T) {
	tour.Exercise(t)
	in := []int{1, 2, 3, 4}
	if got := Reverse(in); !reflect.DeepEqual(got, []int{4, 3, 2, 1}) {
		t.Errorf("Reverse = %v", got)
	}
	if !reflect.DeepEqual(in, []int{1, 2, 3, 4}) {
		t.Errorf("the argument was changed: %v", in)
	}
	if got := Reverse(nil); len(got) != 0 {
		t.Errorf("Reverse(nil) = %v", got)
	}
}

func TestUnique(t *testing.T) {
	tour.Exercise(t)
	if got := Unique([]string{"b", "a", "b", "c", "a"}); !reflect.DeepEqual(got, []string{"b", "a", "c"}) {
		t.Errorf("Unique = %v", got)
	}
}

func TestWordCount(t *testing.T) {
	tour.Exercise(t)
	got := WordCount("the cat and the hat and the bat")
	want := map[string]int{"the": 3, "cat": 1, "and": 2, "hat": 1, "bat": 1}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("WordCount = %v, want %v", got, want)
	}
	if got := WordCount("   "); len(got) != 0 {
		t.Errorf("WordCount of blanks = %v", got)
	}
}
