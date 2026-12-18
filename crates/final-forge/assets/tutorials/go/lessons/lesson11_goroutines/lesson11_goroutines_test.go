package main

import (
	"reflect"
	"testing"
	"time"

	"gotour/internal/tour"
)

func TestPipelineFromTheLesson(t *testing.T) {
	var got []int
	for v := range square(producer(4)) {
		got = append(got, v)
	}
	if !reflect.DeepEqual(got, []int{1, 4, 9, 16}) {
		t.Errorf("pipeline: %v", got)
	}
}

func TestSquares(t *testing.T) {
	tour.Exercise(t)
	if got := Squares(4); !reflect.DeepEqual(got, []int{1, 4, 9, 16}) {
		t.Errorf("Squares(4) = %v", got)
	}
}

// within fails the test when f does not return in time (a hung exercise).
func within(t *testing.T, f func()) {
	t.Helper()
	done := make(chan struct{})
	go func() { f(); close(done) }()
	select {
	case <-done:
	case <-time.After(2 * time.Second):
		t.Fatal("timed out: the function never returned")
	}
}

func TestMerge(t *testing.T) {
	tour.Exercise(t)
	within(t, func() {
		if got := Merge(producer(3), producer(4)); got != 6+10 {
			t.Errorf("Merge = %d, want 16", got)
		}
	})
}

func TestFirstOf(t *testing.T) {
	tour.Exercise(t)
	ready := make(chan string, 1)
	ready <- "b"
	within(t, func() {
		if got := FirstOf(make(chan string), ready); got != "b" {
			t.Errorf("FirstOf = %q", got)
		}
	})
}

func TestCollect(t *testing.T) {
	tour.Exercise(t)
	within(t, func() {
		if got := Collect(producer(10), 3); !reflect.DeepEqual(got, []int{1, 2, 3}) {
			t.Errorf("Collect(3) = %v", got)
		}
		if got := Collect(producer(2), 5); !reflect.DeepEqual(got, []int{1, 2}) {
			t.Errorf("Collect on a short channel = %v", got)
		}
	})
}
