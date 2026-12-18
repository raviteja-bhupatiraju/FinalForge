package main

import (
	"errors"
	"testing"

	"gotour/internal/tour"
)

func TestLookupAndParseAgeHelpers(t *testing.T) {
	_, err := lookup(3)
	if !errors.Is(err, ErrNotFound) {
		t.Errorf("lookup(3) = %v, want ErrNotFound inside", err)
	}
	if _, err := parseAge("x"); err == nil {
		t.Error("parseAge(x) must fail")
	}
}

func TestParseAge(t *testing.T) {
	tour.Exercise(t)
	if n, err := ParseAge("42"); n != 42 || err != nil {
		t.Errorf("ParseAge(42) = %d, %v", n, err)
	}
	if _, err := ParseAge("-1"); !errors.Is(err, ErrNegative) {
		t.Errorf("ParseAge(-1) = %v, want ErrNegative", err)
	}
	if _, err := ParseAge("200"); !errors.Is(err, ErrTooOld) {
		t.Errorf("ParseAge(200) = %v, want ErrTooOld", err)
	}
	_, err := ParseAge("abc")
	var pe *ParseError
	if !errors.As(err, &pe) || pe.Input != "abc" {
		t.Errorf("ParseAge(abc) = %v, want a *ParseError for abc", err)
	}
}

func TestInvalid(t *testing.T) {
	tour.Exercise(t)
	if !Invalid(ParseAge("x")) || Invalid(ParseAge("5")) || Invalid(ParseAge("-5")) {
		t.Error("Invalid is true for text that is no number only")
	}
}

func TestFirstError(t *testing.T) {
	tour.Exercise(t)
	if err := FirstError([]string{"1", "2"}); err != nil {
		t.Errorf("FirstError(ok) = %v", err)
	}
	err := FirstError([]string{"1", "z", "-3"})
	var pe *ParseError
	if !errors.As(err, &pe) || pe.Input != "z" {
		t.Errorf("FirstError = %v, want the error of z", err)
	}
}

func TestSafeIndex(t *testing.T) {
	tour.Exercise(t)
	s := []int{5, 6, 7}
	if SafeIndex(s, 2) != 7 || SafeIndex(s, 3) != -1 || SafeIndex(s, -1) != -1 {
		t.Error("SafeIndex must return the element, or -1 when out of range")
	}
}
