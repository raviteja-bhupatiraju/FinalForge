package main

import (
	"sync"
	"testing"
)

func TestAddFib(t *testing.T) {
	if Add(2, 3) != 5 {
		t.Error("add(2, 3)")
	}
	if Fib(10) != 55 || Fib(0) != 0 || Fib(93) != 12200160415121876738 {
		t.Error("fib")
	}
}

func TestAdler32(t *testing.T) {
	if got := Adler32([]byte("abc")); got != 0x024D0127 {
		t.Errorf("adler32(abc) = %#x", got)
	}
	if Adler32(nil) != 1 {
		t.Error("adler32 of nothing is 1")
	}
}

func TestWordCount(t *testing.T) {
	for text, want := range map[string]int{"a b  c": 3, "": 0, "  \t\n": 0, "one": 1, "héllo wörld": 2} {
		if got := WordCount([]byte(text)); got != want {
			t.Errorf("WordCount(%q) = %d, want %d", text, got, want)
		}
	}
}

func TestSummarize(t *testing.T) {
	s, ok := Summarize([]float64{1, 2, 3})
	if !ok || s != (Stats{Min: 1, Max: 3, Mean: 2}) {
		t.Errorf("Summarize = %+v, %v", s, ok)
	}
	if _, ok := Summarize(nil); ok {
		t.Error("no values: no stats")
	}
}

func TestCounter(t *testing.T) {
	c := NewCounter(5)
	if c.Next() != 5 || c.Next() != 6 || c.Next() != 7 {
		t.Error("counter from 5 gives 5, 6, 7")
	}
	var wg sync.WaitGroup
	shared := NewCounter(0)
	for range 8 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for range 1000 {
				shared.Next()
			}
		}()
	}
	wg.Wait()
	if shared.Next() != 8000 {
		t.Error("concurrent Next lost an update")
	}
}

func TestGreeting(t *testing.T) {
	if Greeting("Ada") != "Hello, Ada!" {
		t.Error(Greeting("Ada"))
	}
}
