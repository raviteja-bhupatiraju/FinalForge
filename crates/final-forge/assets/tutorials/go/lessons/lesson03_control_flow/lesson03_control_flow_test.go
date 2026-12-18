package main

import (
	"testing"

	"gotour/internal/tour"
)

func TestClassify(t *testing.T) {
	for n, want := range map[int]string{-1: "negative", 0: "zero", 2: "even", 3: "odd"} {
		if got := classify(n); got != want {
			t.Errorf("classify(%d) = %q, want %q", n, got, want)
		}
	}
}

func TestFizzBuzz(t *testing.T) {
	tour.Exercise(t)
	for n, want := range map[int]string{1: "1", 3: "Fizz", 5: "Buzz", 15: "FizzBuzz", 30: "FizzBuzz", 14: "14"} {
		if got := FizzBuzz(n); got != want {
			t.Errorf("FizzBuzz(%d) = %q, want %q", n, got, want)
		}
	}
}

func TestSumEvens(t *testing.T) {
	tour.Exercise(t)
	for n, want := range map[int]int{1: 0, 2: 2, 10: 30, 11: 30, 100: 2550} {
		if got := SumEvens(n); got != want {
			t.Errorf("SumEvens(%d) = %d, want %d", n, got, want)
		}
	}
}

func TestCollatz(t *testing.T) {
	tour.Exercise(t)
	for n, want := range map[int]int{1: 0, 2: 1, 6: 8, 27: 111} {
		if got := Collatz(n); got != want {
			t.Errorf("Collatz(%d) = %d, want %d", n, got, want)
		}
	}
}
