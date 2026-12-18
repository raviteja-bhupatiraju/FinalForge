package main

import (
	"reflect"
	"testing"

	"gotour/internal/tour"
)

func TestDivmodAndSafeDivide(t *testing.T) {
	if q, r := divmod(17, 5); q != 3 || r != 2 {
		t.Errorf("divmod = %d %d", q, r)
	}
	if _, err := safeDivide(1, 0); err == nil {
		t.Error("dividing by zero must give an error")
	}
	if v, err := safeDivide(9, 3); v != 3 || err != nil {
		t.Errorf("safeDivide(9,3) = %d, %v", v, err)
	}
}

func TestMinMax(t *testing.T) {
	tour.Exercise(t)
	if lo, hi, ok := MinMax(4, 9, 1, 7); lo != 1 || hi != 9 || !ok {
		t.Errorf("MinMax(4,9,1,7) = %d %d %v", lo, hi, ok)
	}
	if lo, hi, ok := MinMax(-5); lo != -5 || hi != -5 || !ok {
		t.Errorf("MinMax(-5) = %d %d %v", lo, hi, ok)
	}
	if lo, hi, ok := MinMax(); lo != 0 || hi != 0 || ok {
		t.Errorf("MinMax() = %d %d %v", lo, hi, ok)
	}
}

func TestCounter(t *testing.T) {
	tour.Exercise(t)
	a, b := Counter(10), Counter(100)
	got := []int{a(), a(), b(), a(), b()}
	if want := []int{10, 11, 100, 12, 101}; !reflect.DeepEqual(got, want) {
		t.Errorf("got %v, want %v (each counter has its own state)", got, want)
	}
}

func TestCompose(t *testing.T) {
	tour.Exercise(t)
	double := func(x int) int { return x * 2 }
	inc := func(x int) int { return x + 1 }
	if got := Compose(double, inc)(5); got != 12 {
		t.Errorf("Compose(double, inc)(5) = %d, want 12 (inc first)", got)
	}
}

func TestTrace(t *testing.T) {
	tour.Exercise(t)
	if got, want := Trace(), []string{"start", "work", "end"}; !reflect.DeepEqual(got, want) {
		t.Errorf("Trace() = %v, want %v", got, want)
	}
}
