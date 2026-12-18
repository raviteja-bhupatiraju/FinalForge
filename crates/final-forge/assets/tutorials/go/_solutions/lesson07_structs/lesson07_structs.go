// Lesson 07: Structs and methods.
//
// Go has no classes. A struct groups fields; any type you define in your
// package (not only structs) can have methods, written as functions with a
// receiver before the name:
//
//	func (r Rect) Area() float64 { ... }      // value receiver: works on a copy
//	func (r *Rect) Scale(k float64) { ... }   // pointer receiver: can change r
//
// Rules of thumb: use pointer receivers when the method changes the value, when
// the struct is big, or when any other method of the type needs one (keep it
// consistent). Calling a pointer method on an addressable variable works
// without writing &: Go takes the address for you.
//
//   - A struct literal names its fields (Rect{W: 2, H: 3}); fields you leave
//     out have their zero values. Without names, list all fields in order.
//   - There are no constructors; by convention a function NewThing returns
//     a ready value, usually a pointer.
//   - Fields can carry tags (`json:"name"`), used by encoding/json (lesson 16).
//   - Struct values are compared with == when all their fields can be.
//   - Anonymous structs are handy for one-off data and table-driven tests.
package main

import (
	"fmt"
	"strings"
)

// Rect is a rectangle.
type Rect struct {
	W, H float64
}

// Area has a value receiver: it only reads.
func (r Rect) Area() float64 { return r.W * r.H }

// Scale has a pointer receiver: it changes the Rect it is called on.
func (r *Rect) Scale(k float64) {
	r.W *= k
	r.H *= k
}

// String is called by fmt when a Rect is printed (the Stringer interface).
func (r Rect) String() string { return fmt.Sprintf("%gx%g", r.W, r.H) }

// Account shows an unexported field and a constructor.
type Account struct {
	Owner   string
	balance int // lower case: only this package can touch it
}

func NewAccount(owner string) *Account { return &Account{Owner: owner} }

func (a *Account) Deposit(n int) { a.balance += n }
func (a *Account) Balance() int  { return a.balance }

type Celsius float64 // methods work on any named type

func (c Celsius) Fahrenheit() float64 { return float64(c)*9/5 + 32 }

func main() {
	fmt.Println("== structs ==")
	r := Rect{W: 3, H: 4}
	fmt.Println(r, r.Area(), Rect{} == Rect{0, 0})
	r.Scale(2) // the same as (&r).Scale(2)
	fmt.Println(r, r.Area())
	p := &r // a pointer to the struct; fields are reached with the same dot
	p.W = 1
	fmt.Println(*p, r)
	acct := NewAccount("ada")
	acct.Deposit(50)
	acct.Deposit(25)
	fmt.Println(acct.Owner, acct.Balance())
	fmt.Println(Celsius(100).Fahrenheit())

	fmt.Println("== value or pointer? ==")
	rects := []Rect{{1, 1}, {2, 2}}
	for _, x := range rects {
		x.Scale(10) // x is a copy: rects does not change
	}
	fmt.Println(rects)
	for i := range rects {
		rects[i].Scale(10)
	}
	fmt.Println(rects)

	fmt.Println("== anonymous structs and printing ==")
	cfg := struct {
		Host string
		Port int
	}{"localhost", 8080}
	fmt.Printf("%v %+v\n", cfg, cfg)

	fmt.Println("== exercises ==")
	fmt.Println("Perimeter:", Rect{3, 4}.Perimeter())
	sq := Rect{2, 5}
	sq.MakeSquare()
	fmt.Println("MakeSquare:", sq)
	var s Stack
	s.Push(1)
	s.Push(2)
	s.Push(3)
	top, _ := s.Pop()
	fmt.Println("Stack:", top, s.Len(), strings.Repeat("*", s.Len()))
}

// ---- Exercises -----------------------------------------------------------------

// Perimeter is 2*(W+H).
//
// Exercise 1: a method with a value receiver.
func (r Rect) Perimeter() float64 {
	return 2 * (r.W + r.H)
}

// MakeSquare changes the rectangle into a square with the length of its
// longer side.
//
// Exercise 2: a method with a pointer receiver, so the change sticks.
func (r *Rect) MakeSquare() {
	side := max(r.W, r.H)
	r.W, r.H = side, side
}

// Stack is a last-in first-out list of ints. Its zero value is an empty stack
// ready to use.
type Stack struct {
	items []int
}

// Push puts n on top of the stack.
//
// Exercise 3: append to the field (the receiver is a pointer so it can grow).
func (s *Stack) Push(n int) {
	s.items = append(s.items, n)
}

// Pop removes and returns the top item; ok is false when the stack is empty.
func (s *Stack) Pop() (n int, ok bool) {
	if len(s.items) == 0 {
		return 0, false
	}
	n = s.items[len(s.items)-1]
	s.items = s.items[:len(s.items)-1]
	return n, true
}

// Len is the number of items.
func (s *Stack) Len() int {
	return len(s.items)
}
