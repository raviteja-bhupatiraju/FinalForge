// Lesson 02: Variables, types and constants.
//
// Go is statically typed: every value has a type known at compile time, and
// the compiler checks that they fit together. You rarely have to write the
// types, though, because the compiler infers them.
//
//   - var name type = value declares a variable; the short form name := value
//     (inside functions only) declares and infers the type in one go.
//   - A variable without a value starts as the zero value of its type: 0 for
//     numbers, "" for strings, false for bool, nil for pointers, slices, maps...
//     There is no "uninitialized memory" in Go.
//   - The basic types: bool, string, int/int8..int64, uint/uint8..uint64,
//     float32/float64, complex128, and byte (= uint8) and rune (= int32).
//   - There are no implicit conversions between number types: write
//     float64(n) yourself. This avoids a whole class of surprises.
//   - const declares values fixed at compile time. Untyped constants have
//     arbitrary precision and take the type of what they are used with. iota
//     counts up inside a const block and gives you enums.
package main

import "fmt"

// A const block with iota: Sunday is 0, Monday 1, and so on.
type Weekday int

const (
	Sunday Weekday = iota
	Monday
	Tuesday
	Wednesday
	Thursday
	Friday
	Saturday
)

// Types can have methods (lesson 07); String makes fmt print the name.
func (d Weekday) String() string {
	return [...]string{"Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"}[d]
}

// Sizes with iota and a shift: 1<<10, 1<<20, ... (the blank _ skips 0).
const (
	_  = iota
	KB = 1 << (10 * iota)
	MB
	GB
)

func main() {
	fmt.Println("== declaring ==")
	var count int // zero value
	var name string = "gopher"
	ratio := 0.75 // float64, inferred
	ok, n := true, 42
	fmt.Println(count, name, ratio, ok, n)
	fmt.Printf("%T %T %T %T\n", count, name, ratio, ok)

	fmt.Println("== zero values ==")
	var (
		b bool
		s string
		f float64
		p *int
	)
	fmt.Printf("%v %q %v %v\n", b, s, f, p)

	fmt.Println("== conversions ==")
	i := 7
	x := float64(i) / 2 // int and float64 do not mix without a conversion
	fmt.Println(x, int(x), uint8(300&0xff))
	var small int8 = 127
	small++ // integers wrap around silently
	fmt.Println(small)
	fmt.Println(string(rune(65)), 7/2, 7%3, -7/2, 7.0/2)

	fmt.Println("== constants ==")
	const Pi = 3.14159265358979323846 // untyped: usable as float32 or float64
	var r32 float32 = Pi
	fmt.Println(Pi*2, r32)
	fmt.Println(KB, MB, GB)
	fmt.Println(Monday, Friday, Weekday(6))
	fmt.Printf("%d %v %s\n", Wednesday, Wednesday, Wednesday)

	fmt.Println("== exercises ==")
	fmt.Printf("Fahrenheit(100) = %.1f\n", Fahrenheit(100))
	fmt.Printf("IsWeekend(Saturday) = %v, IsWeekend(Monday) = %v\n", IsWeekend(Saturday), IsWeekend(Monday))
	fmt.Printf("HumanSize(3*MB) = %s\n", HumanSize(3*MB))
}

// ---- Exercises -----------------------------------------------------------------

// Fahrenheit converts degrees Celsius to degrees Fahrenheit: c*9/5 + 32.
//
// Exercise 1: remember that Go does not mix number types for you.
func Fahrenheit(c float64) float64 {
	return c*9/5 + 32
}

// IsWeekend reports whether d is a Saturday or a Sunday.
//
// Exercise 2: compare with the constants above.
func IsWeekend(d Weekday) bool {
	return d == Saturday || d == Sunday
}

// HumanSize writes a byte count with the largest unit that fits: 512 gives
// "512 B", 2048 gives "2 KB", 3*MB gives "3 MB" (whole units, rounded down;
// GB is the biggest).
//
// Exercise 3: use the KB, MB and GB constants.
func HumanSize(n int) string {
	switch {
	case n >= GB:
		return fmt.Sprintf("%d GB", n/GB)
	case n >= MB:
		return fmt.Sprintf("%d MB", n/MB)
	case n >= KB:
		return fmt.Sprintf("%d KB", n/KB)
	}
	return fmt.Sprintf("%d B", n)
}
