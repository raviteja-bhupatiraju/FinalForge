// Lesson 01: Hello, Go - packages, main, imports and printing.
//
// Welcome to the Go tour. Every lesson is a small program of its own: a
// folder under lessons/ with one Go file (this one) and a _test.go file with
// its tests. Press F9 to run the lesson that is open, read the output next to
// the code, change something and run it again. At the end of each lesson are
// exercises marked TODO; Help > Language Tours > Check Lesson (Ctrl+Alt+K)
// runs their tests.
//
// What a Go program is made of:
//
//   - Every file starts with a package clause. Code that should become a
//     program is in package main, and the function main is where it starts.
//   - import brings in packages of the standard library (or of other modules).
//     An import you do not use is a compile error: Go keeps files tidy.
//   - Names that start with an upper-case letter (Greeting) are exported, that
//     is visible to other packages; lower-case names are private to the package.
//   - There are no semicolons to type, and the formatter (gofmt, Format
//     Document in the IDE) decides the layout, so all Go code looks alike.
package main

import (
	"fmt"
	"os"
)

// init runs before main, once per package. It is rarely needed; here it just
// shows the order things happen in.
func init() {
	fmt.Println("init runs first")
}

func main() {
	fmt.Println("== printing ==")
	// Println prints its arguments separated by spaces, then a newline.
	fmt.Println("Hello, Go!", 2025, true)
	// Printf formats with verbs: %s string, %d integer, %v any value (the
	// default format), %q quoted string, %T the type of the value.
	fmt.Printf("%s has %d letters\n", "gopher", len("gopher"))
	fmt.Printf("%v is a %T\n", 3.5, 3.5)
	fmt.Printf("%q\n", "quoted")
	// Sprintf returns the text instead of printing it.
	text := fmt.Sprintf("%05.1f|%-6s|%6s|", 3.14159, "ab", "cd")
	fmt.Println(text)
	// Fprintln writes to any io.Writer: here the error stream (not shown
	// in the expected output of this lesson).
	fmt.Fprintln(os.Stderr, "this line goes to standard error")

	fmt.Println("== exercises ==")
	fmt.Printf("Greeting(\"Gopher\") = %q\n", Greeting("Gopher"))
	fmt.Printf("Repeat(\"ab\", 3) = %q\n", Repeat("ab", 3))
}

// ---- Exercises -----------------------------------------------------------------

// Greeting returns "Hello, NAME!" for the name it is given.
//
// Exercise 1: build the text with Sprintf or by joining strings with +.
func Greeting(name string) string {
	return fmt.Sprintf("Hello, %s!", name)
}

// Repeat returns s written n times in a row ("ab", 3 gives "ababab"); n <= 0
// gives the empty string.
//
// Exercise 2: a for loop (the next lessons explain it) or strings.Repeat both work.
func Repeat(s string, n int) string {
	out := ""
	for i := 0; i < n; i++ {
		out += s
	}
	return out
}
