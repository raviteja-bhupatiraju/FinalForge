package main

import (
	"fmt"
	"reflect"
	"testing"

	"gotour/internal/tour"
)

// A table-driven test: the cases are data, the loop is written once.
func TestAbs(t *testing.T) {
	tests := []struct {
		name string
		in   int
		want int
	}{
		{"positive", 3, 3},
		{"negative", -3, 3},
		{"zero", 0, 0},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) { // a subtest: shows up on its own in the results
			if got := Abs(tc.in); got != tc.want {
				t.Errorf("Abs(%d) = %d, want %d", tc.in, got, tc.want)
			}
		})
	}
}

// A helper keeps tests short; t.Helper() makes failures point at the caller.
func checkPrime(t *testing.T, n int, want bool) {
	t.Helper()
	if got := IsPrime(n); got != want {
		t.Errorf("IsPrime(%d) = %v, want %v", n, got, want)
	}
}

func TestIsPrime(t *testing.T) {
	t.Run("seven", func(t *testing.T) { checkPrime(t, 7, true) })
	t.Run("nine", func(t *testing.T) { checkPrime(t, 9, false) })
	t.Run("small", func(t *testing.T) {
		checkPrime(t, 0, false)
		checkPrime(t, 1, false)
		checkPrime(t, 2, true)
	})
}

// An example is documentation that is checked: the Output comment must match.
func ExampleIsPrime() {
	fmt.Println(IsPrime(11), IsPrime(12))
	// Output: true false
}

// A benchmark: go test -bench . -run '^$' ./lessons/lesson14_testing
func BenchmarkIsPrime(b *testing.B) {
	for i := 0; i < b.N; i++ {
		IsPrime(104729)
	}
}

// ---- the exercises' tests ----

func TestClamp(t *testing.T) {
	tour.Exercise(t)
	tests := []struct {
		name      string
		v, lo, hi int
		want      int
	}{
		{"inside", 5, 0, 10, 5},
		{"below", -3, 0, 10, 0},
		{"above", 15, 0, 10, 10},
		{"edges", 10, 0, 10, 10},
		// Add your own case here.
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			if got := Clamp(tc.v, tc.lo, tc.hi); got != tc.want {
				t.Errorf("Clamp(%d, %d, %d) = %d, want %d", tc.v, tc.lo, tc.hi, got, tc.want)
			}
		})
	}
}

func TestMedian(t *testing.T) {
	tour.Exercise(t)
	in := []float64{3, 1, 2}
	if got := Median(in); got != 2 {
		t.Errorf("Median(%v) = %v, want 2", in, got)
	}
	if !reflect.DeepEqual(in, []float64{3, 1, 2}) {
		t.Errorf("Median changed its argument: %v", in)
	}
	if got := Median([]float64{4, 1, 3, 2}); got != 2.5 {
		t.Errorf("even count: %v, want 2.5", got)
	}
	if got := Median(nil); got != 0 {
		t.Errorf("Median(nil) = %v, want 0", got)
	}
}

func TestPrimes(t *testing.T) {
	tour.Exercise(t)
	if got := Primes(20); !reflect.DeepEqual(got, []int{2, 3, 5, 7, 11, 13, 17, 19}) {
		t.Errorf("Primes(20) = %v", got)
	}
	if got := Primes(1); len(got) != 0 {
		t.Errorf("Primes(1) = %v", got)
	}
}
