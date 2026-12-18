// Lesson 14: Testing - go test, table-driven tests, subtests, examples and benchmarks.
//
// Go's testing is built in. A file named x_test.go in the same folder is part
// of the package's tests and is compiled only by go test. Open
// lesson14_testing_test.go next to this file: it shows
//
//   - func TestXxx(t *testing.T): a test. t.Errorf reports a failure and
//     goes on, t.Fatalf stops this test, t.Helper marks a helper function so
//     failures point at its caller, t.Skip skips, t.Cleanup and t.TempDir
//     manage resources.
//   - table-driven tests: a slice of cases and a loop with t.Run(name, ...),
//     the idiom that makes adding a case a one-line change. Subtests can be
//     picked with go test -run 'TestIsPrime/seven'.
//   - func ExampleXxx(): its "// Output:" comment is checked, and godoc shows
//     it as documentation.
//   - func BenchmarkXxx(b *testing.B): run with go test -bench . ; loop b.N times.
//   - func FuzzXxx(f *testing.F): fuzzing tries generated inputs.
//
// Useful commands (all are in the IDE's Test menu and Test Explorer, too):
//
//	go test ./...              every package of the module
//	go test -run TestAbs -v    one test, verbose
//	go test -race              look for data races
//	go test -cover             coverage; -coverprofile=c.out and go tool cover -html=c.out
//	go vet ./...               static checks; go test runs the important ones itself
//
// Compare with your language's other test frameworks: Go has no assertions in
// the standard library on purpose. An if and a clear message are the style.
package main

import (
	"fmt"
	"slices"
)

// Abs returns the absolute value of n.
func Abs(n int) int {
	if n < 0 {
		return -n
	}
	return n
}

// IsPrime reports whether n is a prime number.
func IsPrime(n int) bool {
	if n < 2 {
		return false
	}
	for d := 2; d*d <= n; d++ {
		if n%d == 0 {
			return false
		}
	}
	return true
}

func main() {
	fmt.Println("== functions under test ==")
	fmt.Println(Abs(-5), Abs(3), IsPrime(7), IsPrime(9))
	fmt.Println("Run the tests: Help > Language Tours > Check Lesson, or `go test -v ./lessons/lesson14_testing`.")

	fmt.Println("== exercises ==")
	fmt.Println("Clamp(15, 0, 10) =", Clamp(15, 0, 10), "| Clamp(-3, 0, 10) =", Clamp(-3, 0, 10), "| Clamp(5, 0, 10) =", Clamp(5, 0, 10))
	fmt.Println("Median:", Median([]float64{3, 1, 2}), Median([]float64{4, 1, 3, 2}))
	fmt.Println("Primes(20):", Primes(20))
}

// ---- Exercises -----------------------------------------------------------------

// Clamp limits v to the range lo..hi.
//
// Exercise 1: make the tests in the _test file pass. Then add a case of your
// own to the table in TestClamp and see that it runs.
func Clamp(v, lo, hi int) int {
	return max(lo, min(v, hi))
}

// Median returns the middle value of nums (the mean of the two middle ones
// for an even count) without changing nums, and 0 for no numbers.
//
// Exercise 2: copy, sort (slices.Sort) and pick.
func Median(nums []float64) float64 {
	if len(nums) == 0 {
		return 0
	}
	s := append([]float64(nil), nums...)
	slices.Sort(s)
	mid := len(s) / 2
	if len(s)%2 == 1 {
		return s[mid]
	}
	return (s[mid-1] + s[mid]) / 2
}

// Primes returns the prime numbers up to and including limit.
//
// Exercise 3: use IsPrime from above.
func Primes(limit int) []int {
	var out []int
	for n := 2; n <= limit; n++ {
		if IsPrime(n) {
			out = append(out, n)
		}
	}
	return out
}
