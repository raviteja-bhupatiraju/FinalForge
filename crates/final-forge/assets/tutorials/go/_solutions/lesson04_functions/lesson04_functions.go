// Lesson 04: Functions - multiple results, closures and defer.
//
//   - A function can return several values. The idiom for failure is a
//     last result of type error (lesson 09): v, err := f().
//   - Results can be named; a bare return then returns them. Use that for
//     short functions and for documentation, not everywhere.
//   - Parameters are passed by value (a copy). A variadic parameter (nums
//     ...int) receives zero or more arguments as a slice; pass a slice with
//     s....
//   - Functions are values: assign them, pass them, return them. A function
//     literal that uses variables of its surroundings is a closure and keeps
//     those variables alive.
//   - defer schedules a call to run when the surrounding function returns,
//     whatever the way it returns. Deferred calls run last-in first-out and
//     are how Go closes files and unlocks mutexes. Arguments of a deferred
//     call are evaluated at the defer statement.
//   - panic stops the normal flow; recover, called in a deferred function,
//     catches it. Panics are for bugs, errors are for expected failures.
package main

import (
	"fmt"
	"strings"
)

func divmod(a, b int) (int, int) { return a / b, a % b }

// Named results: the deferred function can still change them.
func safeDivide(a, b int) (result int, err error) {
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("recovered: %v", r)
		}
	}()
	return a / b, nil // dividing by zero panics at run time
}

func sum(nums ...int) int {
	total := 0
	for _, n := range nums {
		total += n
	}
	return total
}

func apply(f func(int) int, values []int) []int {
	out := make([]int, 0, len(values))
	for _, v := range values {
		out = append(out, f(v))
	}
	return out
}

func adder(step int) func(int) int {
	return func(x int) int { return x + step } // step lives on in the closure
}

func main() {
	fmt.Println("== multiple results ==")
	q, r := divmod(17, 5)
	fmt.Println("17 / 5 =", q, "remainder", r)
	_, only := divmod(9, 4) // _ ignores a result
	fmt.Println(only)
	fmt.Println(safeDivide(7, 2))
	fmt.Println(safeDivide(7, 0))

	fmt.Println("== variadic ==")
	fmt.Println(sum(), sum(1, 2, 3), sum([]int{4, 5, 6}...))

	fmt.Println("== functions are values ==")
	fmt.Println(apply(adder(10), []int{1, 2, 3}))
	fmt.Println(apply(func(x int) int { return x * x }, []int{1, 2, 3}))

	fmt.Println("== defer ==")
	for i := 0; i < 3; i++ {
		defer fmt.Println("deferred", i) // runs when main returns, last first
	}
	var sb strings.Builder
	func() {
		defer sb.WriteString(" world")
		sb.WriteString("hello")
	}()
	fmt.Println(sb.String())

	fmt.Println("== exercises ==")
	lo, hi, ok := MinMax(4, 9, 1, 7)
	fmt.Println("MinMax(4,9,1,7) =", lo, hi, ok)
	_, _, ok = MinMax()
	fmt.Println("MinMax() ok =", ok)
	next := Counter(10)
	fmt.Println("Counter:", next(), next(), next())
	fmt.Println("Compose:", Compose(adder(1), adder(10))(5))
	fmt.Println("Trace:", strings.Join(Trace(), ","))
}

// ---- Exercises -----------------------------------------------------------------

// MinMax returns the smallest and largest of nums, and ok = false (with zero
// values) when there are none.
//
// Exercise 1: a variadic parameter and three results.
func MinMax(nums ...int) (lo, hi int, ok bool) {
	if len(nums) == 0 {
		return 0, 0, false
	}
	lo, hi = nums[0], nums[0]
	for _, n := range nums[1:] {
		lo = min(lo, n)
		hi = max(hi, n)
	}
	return lo, hi, true
}

// Counter returns a function that gives start, start+1, start+2, ... on
// every call.
//
// Exercise 2: a closure over a variable.
func Counter(start int) func() int {
	n := start - 1
	return func() int {
		n++
		return n
	}
}

// Compose returns the function x -> f(g(x)).
//
// Exercise 3: a function that returns a function.
func Compose(f, g func(int) int) func(int) int {
	return func(x int) int { return f(g(x)) }
}

// Trace returns the steps "start", "work", "end" in this order, by calling
// log (below) in a function that uses defer for "end" and runs "work" before
// the deferred call fires.
//
// Exercise 4: defer runs when the function returns, not where it is written.
func Trace() []string {
	var steps []string
	log := func(s string) { steps = append(steps, s) }
	func() {
		log("start")
		defer log("end")
		log("work")
	}()
	return steps
}
