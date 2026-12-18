package main

import (
	"testing"

	"gotour/internal/tour"
)

func TestRectAndAccount(t *testing.T) {
	r := Rect{3, 4}
	r.Scale(2)
	if r.Area() != 48 {
		t.Errorf("area after Scale: %v", r.Area())
	}
	a := NewAccount("x")
	a.Deposit(5)
	if a.Balance() != 5 || r.String() != "6x8" {
		t.Errorf("balance %d, rect %s", a.Balance(), r)
	}
}

func TestPerimeter(t *testing.T) {
	tour.Exercise(t)
	if got := (Rect{3, 4}).Perimeter(); got != 14 {
		t.Errorf("Perimeter = %v, want 14", got)
	}
}

func TestMakeSquare(t *testing.T) {
	tour.Exercise(t)
	r := Rect{2, 5}
	r.MakeSquare()
	if r != (Rect{5, 5}) {
		t.Errorf("after MakeSquare: %v, want 5x5", r)
	}
}

func TestStack(t *testing.T) {
	tour.Exercise(t)
	var s Stack
	if _, ok := s.Pop(); ok {
		t.Error("Pop on an empty stack must report ok = false")
	}
	s.Push(1)
	s.Push(2)
	if s.Len() != 2 {
		t.Fatalf("Len = %d, want 2", s.Len())
	}
	if n, ok := s.Pop(); n != 2 || !ok {
		t.Errorf("Pop = %d, %v", n, ok)
	}
	if n, _ := s.Pop(); n != 1 || s.Len() != 0 {
		t.Errorf("second Pop = %d, Len = %d", n, s.Len())
	}
}
