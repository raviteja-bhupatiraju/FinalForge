// Lesson 09: Errors - values, wrapping, errors.Is and errors.As.
//
// Go has no exceptions for expected failures. A function that can fail returns
// an error as its last result; the caller checks it right away:
//
//	f, err := os.Open(name)
//	if err != nil {
//		return fmt.Errorf("open config: %w", err)
//	}
//
// error is a tiny interface (Error() string), so anything can be one.
//
//   - errors.New("text") and fmt.Errorf make errors. %w in Errorf wraps
//     another error so the cause is kept.
//   - A sentinel error is a package-level variable (io.EOF, os.ErrNotExist)
//     that callers compare with errors.Is(err, target); Is looks through the
//     whole chain of wrapped errors.
//   - A custom error type carries data. errors.As(err, &target) finds the first
//     error in the chain of that type and fills target.
//   - errors.Join combines several errors into one.
//   - Add context when you pass an error up ("read config: ..."), handle it
//     once (log or show it), and do not both log and return it.
//   - panic/recover are for programmer errors, not for control flow.
package main

import (
	"errors"
	"fmt"
	"strconv"
)

// A sentinel error.
var ErrNotFound = errors.New("not found")

// A custom error type with data.
type ParseError struct {
	Input string
	Err   error
}

func (e *ParseError) Error() string { return fmt.Sprintf("parse %q: %v", e.Input, e.Err) }
func (e *ParseError) Unwrap() error { return e.Err } // lets errors.Is/As see through it

var users = map[int]string{1: "ann", 2: "bob"}

func lookup(id int) (string, error) {
	name, ok := users[id]
	if !ok {
		return "", fmt.Errorf("user %d: %w", id, ErrNotFound)
	}
	return name, nil
}

func parseAge(s string) (int, error) {
	n, err := strconv.Atoi(s)
	if err != nil {
		return 0, &ParseError{Input: s, Err: err}
	}
	return n, nil
}

func main() {
	fmt.Println("== returning and checking ==")
	if name, err := lookup(1); err == nil {
		fmt.Println("found", name)
	}
	_, err := lookup(9)
	fmt.Println(err)

	fmt.Println("== errors.Is ==")
	fmt.Println(errors.Is(err, ErrNotFound), err == ErrNotFound)
	fmt.Println(errors.Unwrap(err) == ErrNotFound)

	fmt.Println("== errors.As ==")
	_, err = parseAge("12x")
	var pe *ParseError
	if errors.As(err, &pe) {
		fmt.Println("bad input:", pe.Input)
		fmt.Println("cause:", pe.Err)
	}
	var numErr *strconv.NumError // the cause is a *strconv.NumError
	fmt.Println(errors.As(err, &numErr), numErr.Func, errors.Is(err, strconv.ErrSyntax))

	fmt.Println("== Join ==")
	both := errors.Join(ErrNotFound, errors.New("second problem"))
	fmt.Println(both, "|", errors.Is(both, ErrNotFound))

	fmt.Println("== exercises ==")
	for _, in := range []string{"42", "-1", "abc", "200"} {
		n, err := ParseAge(in)
		fmt.Printf("ParseAge(%q) = %d, %v | too old? %v | negative? %v\n", in, n, err, errors.Is(err, ErrTooOld), errors.Is(err, ErrNegative))
	}
	fmt.Println("Invalid:", Invalid(ParseAge("x")), Invalid(ParseAge("5")))
	fmt.Println("FirstError:", FirstError([]string{"1", "2", "z", "-3"}))
	fmt.Println("SafeIndex:", SafeIndex([]int{1, 2, 3}, 1), SafeIndex([]int{1, 2, 3}, 7))
}

// ---- Exercises -----------------------------------------------------------------

var (
	ErrNegative = errors.New("negative age")
	ErrTooOld   = errors.New("age above 150")
)

// ParseAge turns text into an age. A number that is not an integer gives a
// *ParseError (wrapping the strconv error); a negative one wraps ErrNegative
// and one above 150 wraps ErrTooOld, both with fmt.Errorf and %w.
//
// Exercise 1: build the errors so that errors.Is and errors.As find them.
func ParseAge(s string) (int, error) {
	n, err := strconv.Atoi(s)
	if err != nil {
		return 0, &ParseError{Input: s, Err: err}
	}
	if n < 0 {
		return 0, fmt.Errorf("age %d: %w", n, ErrNegative)
	}
	if n > 150 {
		return 0, fmt.Errorf("age %d: %w", n, ErrTooOld)
	}
	return n, nil
}

// Invalid reports whether err is a *ParseError, that is the input was not a
// number at all (and not merely out of range). It takes the two results of
// ParseAge so the call Invalid(ParseAge(s)) works.
//
// Exercise 2: errors.As.
func Invalid(_ int, err error) bool {
	var pe *ParseError
	return errors.As(err, &pe)
}

// FirstError parses all the texts as ages and returns the first error, or nil
// when all are fine.
//
// Exercise 3: loop and return early.
func FirstError(inputs []string) error {
	for _, in := range inputs {
		if _, err := ParseAge(in); err != nil {
			return err
		}
	}
	return nil
}

// SafeIndex returns s[i], or -1 when i is out of range - by recovering from
// the panic an out-of-range index causes (normally you would check the length
// instead; this shows how recover works).
//
// Exercise 4: a deferred function that calls recover and sets the result.
func SafeIndex(s []int, i int) (v int) {
	defer func() {
		if recover() != nil {
			v = -1
		}
	}()
	return s[i]
}
