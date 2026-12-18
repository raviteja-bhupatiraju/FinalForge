// Lesson 03: Control flow - if, for, switch and range.
//
// Go has few control structures, and they are flexible:
//
//   - if has no parentheses around the condition but always needs braces. It
//     can start with a short statement whose variables live in the if and
//     its else branches: if v, ok := m[k]; ok { ... }.
//   - for is the only loop. It has three forms: for init; cond; post { },
//     for cond { } (a while loop) and for { } (forever, leave with break).
//     for i := range 5 counts 0..4 (Go 1.22), for i, v := range slice walks a
//     collection, and range over a string gives its runes (lesson 06).
//   - switch does not fall through: each case ends by itself. A case can list
//     several values, switch can have no tag (a clean if-else chain), and
//     fallthrough exists if you really want the C behavior.
//   - break and continue can name an outer loop with a label.
//   - goto exists but you will almost never need it.
package main

import (
	"fmt"
	"strings"
)

func classify(n int) string {
	switch {
	case n < 0:
		return "negative"
	case n == 0:
		return "zero"
	case n%2 == 0:
		return "even"
	default:
		return "odd"
	}
}

func main() {
	fmt.Println("== if ==")
	if n := 7; n%2 == 1 {
		fmt.Println(n, "is odd")
	} else {
		fmt.Println(n, "is even")
	}

	fmt.Println("== for ==")
	sum := 0
	for i := 1; i <= 5; i++ {
		sum += i
	}
	fmt.Println("sum 1..5 =", sum)
	n := 1
	for n < 100 { // like while
		n *= 3
	}
	fmt.Println("first power of 3 above 100:", n)
	for i := range 3 { // Go 1.22: range over an integer
		fmt.Print(i, " ")
	}
	fmt.Println()
	for i, name := range []string{"a", "b", "c"} {
		fmt.Print(i, "=", name, " ")
	}
	fmt.Println()

	fmt.Println("== switch ==")
	for _, v := range []int{-3, 0, 4, 9} {
		fmt.Printf("%d is %s\n", v, classify(v))
	}
	switch day := "sat"; day {
	case "sat", "sun":
		fmt.Println("weekend")
	default:
		fmt.Println("weekday")
	}
	// A type switch asks for the dynamic type of an interface value (lesson 08).
	for _, v := range []any{1, "two", 3.0, nil} {
		switch x := v.(type) {
		case int:
			fmt.Println("int", x+1)
		case string:
			fmt.Println("string", strings.ToUpper(x))
		case nil:
			fmt.Println("nil")
		default:
			fmt.Printf("other %T\n", x)
		}
	}

	fmt.Println("== labels ==")
outer:
	for i := 1; i <= 3; i++ {
		for j := 1; j <= 3; j++ {
			if j == 3 {
				continue outer
			}
			if i == 3 {
				break outer
			}
			fmt.Print(i*10+j, " ")
		}
	}
	fmt.Println()

	fmt.Println("== exercises ==")
	fmt.Println("FizzBuzz(15) =", FizzBuzz(15), "| FizzBuzz(9) =", FizzBuzz(9), "| FizzBuzz(7) =", FizzBuzz(7))
	fmt.Println("SumEvens(10) =", SumEvens(10))
	fmt.Println("Collatz(27) =", Collatz(27))
}

// ---- Exercises -----------------------------------------------------------------

// FizzBuzz returns "Fizz" for multiples of 3, "Buzz" for multiples of 5,
// "FizzBuzz" for both, and the number itself written out otherwise.
//
// Exercise 1: a switch without a tag reads well here.
func FizzBuzz(n int) string {
	switch {
	case n%15 == 0:
		return "FizzBuzz"
	case n%3 == 0:
		return "Fizz"
	case n%5 == 0:
		return "Buzz"
	}
	return fmt.Sprint(n)
}

// SumEvens adds the even numbers from 1 up to and including limit.
//
// Exercise 2: a for loop with an if, or a loop that steps by 2.
func SumEvens(limit int) int {
	total := 0
	for i := 2; i <= limit; i += 2 {
		total += i
	}
	return total
}

// Collatz counts the steps the Collatz sequence of n takes to reach 1: when
// n is even halve it, otherwise take 3n+1. Collatz(1) is 0, Collatz(6) is 8.
//
// Exercise 3: a for loop whose condition is n != 1.
func Collatz(n int) int {
	steps := 0
	for n != 1 {
		if n%2 == 0 {
			n /= 2
		} else {
			n = 3*n + 1
		}
		steps++
	}
	return steps
}
