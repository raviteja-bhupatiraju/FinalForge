// Lesson 13: Generics - type parameters and constraints.
//
// Since Go 1.18 functions and types can have type parameters, written in
// square brackets, so one implementation works for many types:
//
//		func Map[T, U any](s []T, f func(T) U) []U
//
//	  - The constraint after each parameter says what the type must support.
//	    any allows everything; comparable allows == and !=; an interface with
//	    a type set, such as ~int | ~float64, allows those types (the ~ includes
//	    types defined from them). The standard library offers cmp.Ordered
//	    (everything that has < and >).
//	  - The compiler infers the type arguments from the call (Map(nums, f)); you
//	    can write them out (Map[int, string](...)) when it cannot.
//	  - A generic type has parameters too: type Stack[T any] struct{ items []T }.
//	    Its methods repeat the parameter in the receiver: func (s *Stack[T]) Push.
//	  - Methods cannot have type parameters of their own.
//	  - Use generics for containers and for functions that work the same on
//	    many types (Map, Filter, Max); an interface is better when different
//	    types behave differently. Do not reach for them too early.
package main

import (
	"cmp"
	"fmt"
	"strings"
)

// Number is a constraint: any type whose underlying type is one of these.
type Number interface {
	~int | ~int64 | ~float64
}

func Sum[T Number](nums []T) T {
	var total T
	for _, n := range nums {
		total += n
	}
	return total
}

func MaxOf[T cmp.Ordered](a, b T) T {
	if a > b {
		return a
	}
	return b
}

func Map[T, U any](s []T, f func(T) U) []U {
	out := make([]U, 0, len(s))
	for _, v := range s {
		out = append(out, f(v))
	}
	return out
}

// A generic type.
type Pair[K comparable, V any] struct {
	Key K
	Val V
}

func (p Pair[K, V]) String() string { return fmt.Sprintf("%v=%v", p.Key, p.Val) }

type MyInt int

func main() {
	fmt.Println("== functions ==")
	fmt.Println(Sum([]int{1, 2, 3}), Sum([]float64{1.5, 2.5}), Sum([]MyInt{4, 5}))
	fmt.Println(MaxOf(3, 8), MaxOf("pear", "apple"), MaxOf[float64](2, 1.5))
	words := Map([]int{1, 2, 3}, func(n int) string { return strings.Repeat("*", n) })
	fmt.Println(words)

	fmt.Println("== types ==")
	p := Pair[string, int]{"age", 30}
	fmt.Println(p)
	ps := []Pair[string, int]{{"a", 1}, {"b", 2}}
	fmt.Println(ps)

	fmt.Println("== exercises ==")
	fmt.Println("Filter:", Filter([]int{1, 2, 3, 4, 5, 6}, func(n int) bool { return n%2 == 0 }))
	fmt.Println("Reduce:", Reduce([]string{"a", "b", "c"}, "", func(acc, s string) string { return acc + s }))
	fmt.Println("Keys:", len(Keys(map[string]int{"x": 1, "y": 2})))
	s := &Stack[string]{}
	s.Push("a")
	s.Push("b")
	top, _ := s.Pop()
	fmt.Println("Stack:", top, s.Len())
	fmt.Println("Index:", Index([]string{"a", "b", "c"}, "c"), Index([]float64{1.5}, 2))
}

// ---- Exercises -----------------------------------------------------------------

// Filter returns the elements of s for which keep returns true, in order.
//
// Exercise 1: write the generic body.
func Filter[T any](s []T, keep func(T) bool) []T {
	var out []T
	for _, v := range s {
		if keep(v) {
			out = append(out, v)
		}
	}
	return out
}

// Reduce folds s into one value: acc starts as init and becomes f(acc, v)
// for every v.
//
// Exercise 2: two type parameters, T for the elements and A for the result.
func Reduce[T, A any](s []T, init A, f func(A, T) A) A {
	acc := init
	for _, v := range s {
		acc = f(acc, v)
	}
	return acc
}

// Keys returns the keys of m in no particular order.
func Keys[K comparable, V any](m map[K]V) []K {
	out := make([]K, 0, len(m))
	for k := range m {
		out = append(out, k)
	}
	return out
}

// Index returns the position of the first element equal to v, or -1.
//
// Exercise 3: comparable lets you use ==.
func Index[T comparable](s []T, v T) int {
	for i, x := range s {
		if x == v {
			return i
		}
	}
	return -1
}

// Stack is a generic last-in first-out list.
type Stack[T any] struct {
	items []T
}

// Push puts v on top.
//
// Exercise 4: a generic type and its methods.
func (s *Stack[T]) Push(v T) {
	s.items = append(s.items, v)
}

// Pop takes the top element off; ok is false when the stack is empty.
func (s *Stack[T]) Pop() (v T, ok bool) {
	if len(s.items) == 0 {
		return v, false
	}
	v = s.items[len(s.items)-1]
	s.items = s.items[:len(s.items)-1]
	return v, true
}

// Len is the number of elements.
func (s *Stack[T]) Len() int {
	return len(s.items)
}
