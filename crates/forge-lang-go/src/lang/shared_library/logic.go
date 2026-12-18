package main

import "sync/atomic"

// This file is plain Go: no cgo, so go test runs it directly.

// Add returns a + b, wrapping around on overflow.
func Add(a, b int64) int64 { return a + b }

// Fib returns the n-th Fibonacci number modulo 2^64.
func Fib(n uint32) uint64 {
	a, b := uint64(0), uint64(1)
	for ; n > 0; n-- {
		a, b = b, a+b
	}
	return a
}

// Adler32 returns the Adler-32 checksum of data (the one zlib uses).
func Adler32(data []byte) uint32 {
	const mod = 65521
	a, b := uint32(1), uint32(0)
	for _, c := range data {
		a = (a + uint32(c)) % mod
		b = (b + a) % mod
	}
	return b<<16 | a
}

func isSpace(c byte) bool {
	return c == ' ' || (c >= '\t' && c <= '\r')
}

// WordCount counts the runs of bytes that are not ASCII whitespace.
func WordCount(text []byte) int {
	words, inWord := 0, false
	for _, c := range text {
		if space := isSpace(c); inWord == space {
			inWord = !space
			if inWord {
				words++
			}
		}
	}
	return words
}

// Stats holds the minimum, maximum and mean of a set of values.
type Stats struct{ Min, Max, Mean float64 }

// Summarize returns the Stats of values, and false when there are none.
func Summarize(values []float64) (Stats, bool) {
	if len(values) == 0 {
		return Stats{}, false
	}
	s := Stats{Min: values[0], Max: values[0]}
	sum := 0.0
	for _, v := range values {
		s.Min, s.Max = min(s.Min, v), max(s.Max, v)
		sum += v
	}
	s.Mean = sum / float64(len(values))
	return s, true
}

// Counter hands out consecutive numbers; safe for concurrent use.
type Counter struct{ next atomic.Int64 }

// NewCounter returns a Counter whose first Next is start.
func NewCounter(start int64) *Counter {
	c := &Counter{}
	c.next.Store(start)
	return c
}

// Next returns the current value and advances the counter.
func (c *Counter) Next() int64 { return c.next.Add(1) - 1 }

// Greeting returns "Hello, <name>!".
func Greeting(name string) string { return "Hello, " + name + "!" }
