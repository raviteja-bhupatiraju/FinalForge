// Package ids lives in an internal folder: only code inside
// gotour/lessons/lesson15_packages (the parent of "internal") may import it.
// The compiler enforces this, so internal is how Go modules keep their
// implementation details private.
package ids

import "fmt"

// Sequence hands out ids like "item-1", "item-2", ...
type Sequence struct {
	prefix string
	last   int
}

// NewSequence starts a sequence.
func NewSequence(prefix string) *Sequence { return &Sequence{prefix: prefix} }

// Next returns the next id.
func (s *Sequence) Next() string {
	s.last++
	return fmt.Sprintf("%s-%d", s.prefix, s.last)
}
