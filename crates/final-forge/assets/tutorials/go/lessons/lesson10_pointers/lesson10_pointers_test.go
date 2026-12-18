package main

import (
	"reflect"
	"testing"

	"gotour/internal/tour"
)

func TestListString(t *testing.T) {
	l := &Node{1, &Node{2, nil}}
	if ListString(l) != "1 -> 2" || ListString(nil) != "(empty)" {
		t.Errorf("ListString: %q", ListString(l))
	}
}

func TestSwap(t *testing.T) {
	tour.Exercise(t)
	a, b := 1, 2
	Swap(&a, &b)
	if a != 2 || b != 1 {
		t.Errorf("after Swap: %d %d", a, b)
	}
}

func TestDoubleAll(t *testing.T) {
	tour.Exercise(t)
	s := []int{1, 2, 3}
	DoubleAll(s)
	if !reflect.DeepEqual(s, []int{2, 4, 6}) {
		t.Errorf("DoubleAll: %v", s)
	}
}

func TestLinkedList(t *testing.T) {
	tour.Exercise(t)
	var l *Node
	for i := 3; i >= 1; i-- {
		l = Prepend(l, i)
	}
	if ListString(l) != "1 -> 2 -> 3" {
		t.Fatalf("Prepend built %q", ListString(l))
	}
	if Length(l) != 3 || Length(nil) != 0 {
		t.Errorf("Length = %d", Length(l))
	}
	if got := ListString(ReverseList(l)); got != "3 -> 2 -> 1" {
		t.Errorf("ReverseList = %q", got)
	}
	if ReverseList(nil) != nil {
		t.Error("ReverseList(nil) must be nil")
	}
}
