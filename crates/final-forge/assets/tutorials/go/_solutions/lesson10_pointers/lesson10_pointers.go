// Lesson 10: Pointers.
//
// A pointer holds the address of a value. &x takes the address of x, *p
// follows the pointer. The type of a pointer to int is *int.
//
//   - Go passes everything by value, so a function that must change its
//     argument takes a pointer. Slices, maps and channels already contain
//     references to their data, so they rarely need a pointer.
//   - The zero value of a pointer is nil; following a nil pointer panics.
//   - There is no pointer arithmetic (the unsafe package aside).
//   - new(T) allocates a zero T and returns *T; &T{...} does the same with a
//     value. The garbage collector frees memory when nothing points to it, so
//     returning the address of a local variable is fine: it "escapes" to the heap.
//   - p.field works for pointers to structs: the * is implied.
//   - Pointers let you share and mutate (a linked list, a tree) and mark
//     "no value" with nil; values are simpler and often faster, so start with
//     values and use pointers when you need one of the above.
package main

import "fmt"

type Node struct {
	Value int
	Next  *Node
}

func incrementValue(n int) { n++ }
func incrementPtr(n *int)  { *n++ }

func newCounter() *int {
	c := 0
	return &c // c lives on after the function returns
}

func main() {
	fmt.Println("== basics ==")
	x := 10
	p := &x
	fmt.Println(x, *p, p == &x)
	*p = 20
	fmt.Println(x)
	incrementValue(x)
	fmt.Println("after incrementValue:", x)
	incrementPtr(&x)
	fmt.Println("after incrementPtr:", x)

	fmt.Println("== new and escaping ==")
	q := new(int)
	*q += 5
	fmt.Println(*q)
	c := newCounter()
	*c += 3
	fmt.Println(*c)

	fmt.Println("== nil ==")
	var np *int
	fmt.Println(np == nil)
	if np != nil {
		fmt.Println(*np) // never reached; *np on nil would panic
	}

	fmt.Println("== a linked list ==")
	var head *Node
	for i := 3; i >= 1; i-- {
		head = &Node{Value: i, Next: head}
	}
	for n := head; n != nil; n = n.Next {
		fmt.Print(n.Value, " ")
	}
	fmt.Println()

	fmt.Println("== exercises ==")
	a, b := 1, 2
	Swap(&a, &b)
	fmt.Println("Swap:", a, b)
	vals := []int{1, 2, 3}
	DoubleAll(vals)
	fmt.Println("DoubleAll:", vals)
	list := Prepend(Prepend(Prepend(nil, 3), 2), 1)
	fmt.Println("List:", ListString(list), "length", Length(list))
	fmt.Println("Reverse:", ListString(ReverseList(list)))
}

// ---- Exercises -----------------------------------------------------------------

// Swap exchanges the values the two pointers point to.
//
// Exercise 1: *a, *b = *b, *a.
func Swap(a, b *int) {
	*a, *b = *b, *a
}

// DoubleAll multiplies every element of s by two, in place.
//
// Exercise 2: element pointers: p := &s[i], or just assign s[i].
func DoubleAll(s []int) {
	for i := range s {
		s[i] *= 2
	}
}

// Prepend returns a list whose first node holds v, followed by list.
func Prepend(list *Node, v int) *Node {
	return &Node{Value: v, Next: list}
}

// Length counts the nodes of the list (nil is the empty list).
func Length(list *Node) int {
	n := 0
	for ; list != nil; list = list.Next {
		n++
	}
	return n
}

// ReverseList reverses the list by turning the Next pointers around and
// returns the new first node.
//
// Exercise 3: keep prev, current and next while walking.
func ReverseList(list *Node) *Node {
	var prev *Node
	for list != nil {
		next := list.Next
		list.Next = prev
		prev, list = list, next
	}
	return prev
}

// ListString writes a list as "1 -> 2 -> 3" (a helper, not an exercise).
func ListString(list *Node) string {
	if list == nil {
		return "(empty)"
	}
	s := fmt.Sprint(list.Value)
	for n := list.Next; n != nil; n = n.Next {
		s += fmt.Sprint(" -> ", n.Value)
	}
	return s
}
