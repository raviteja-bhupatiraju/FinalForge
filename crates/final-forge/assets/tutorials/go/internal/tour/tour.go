// Package tour is the small helper the lessons' tests share.
//
// Every lesson ends with exercises (marked TODO). Their tests start with
// tour.Exercise(t): the test is skipped in a plain "go test" so a fresh tour
// stays green, and it runs when Check Lesson passes -tryexercises.
package tour

import (
	"flag"
	"testing"
)

var try = flag.Bool("tryexercises", false, "run the tests of the exercises (Check Lesson does)")

// Exercise skips the calling test unless the exercises are being checked.
func Exercise(t *testing.T) {
	t.Helper()
	if !*try {
		t.Skip("exercise: Check Lesson runs it (go test -args -tryexercises)")
	}
}
