package main

import (
	"fmt"
	"testing"

	"gotour/internal/tour"
)

// A test is a function named TestXxx that takes a *testing.T. go test (and
// Check Lesson) runs it; t.Errorf reports a failure and goes on, t.Fatalf stops.

func TestPrintfFormats(t *testing.T) {
	// The examples of the lesson are checked here and always run.
	if got := fmt.Sprintf("%05.1f|%-6s|%6s|", 3.14159, "ab", "cd"); got != "003.1|ab    |    cd|" {
		t.Errorf("got %q", got)
	}
}

func TestGreeting(t *testing.T) {
	tour.Exercise(t)
	if got := Greeting("Gopher"); got != "Hello, Gopher!" {
		t.Errorf("Greeting(Gopher) = %q, want %q", got, "Hello, Gopher!")
	}
}

func TestRepeat(t *testing.T) {
	tour.Exercise(t)
	cases := []struct {
		s    string
		n    int
		want string
	}{{"ab", 3, "ababab"}, {"x", 1, "x"}, {"x", 0, ""}, {"x", -2, ""}}
	for _, c := range cases {
		if got := Repeat(c.s, c.n); got != c.want {
			t.Errorf("Repeat(%q, %d) = %q, want %q", c.s, c.n, got, c.want)
		}
	}
}
