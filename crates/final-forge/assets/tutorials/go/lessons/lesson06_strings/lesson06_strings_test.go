package main

import (
	"testing"

	"gotour/internal/tour"
)

func TestReverseString(t *testing.T) {
	tour.Exercise(t)
	for in, want := range map[string]string{"abc": "cba", "": "", "世界": "界世", "héllo": "olléh"} {
		if got := ReverseString(in); got != want {
			t.Errorf("ReverseString(%q) = %q, want %q", in, got, want)
		}
	}
}

func TestIsPalindrome(t *testing.T) {
	tour.Exercise(t)
	for in, want := range map[string]bool{"A man, a plan, a canal: Panama": true, "Gopher": false, "": true, "No lemon, no melon": true, "ab": false} {
		if got := IsPalindrome(in); got != want {
			t.Errorf("IsPalindrome(%q) = %v, want %v", in, got, want)
		}
	}
}

func TestInitials(t *testing.T) {
	tour.Exercise(t)
	for in, want := range map[string]string{"grace brewster hopper": "GBH", "  ada   lovelace ": "AL", "": "", "émile zola": "ÉZ"} {
		if got := Initials(in); got != want {
			t.Errorf("Initials(%q) = %q, want %q", in, got, want)
		}
	}
}
