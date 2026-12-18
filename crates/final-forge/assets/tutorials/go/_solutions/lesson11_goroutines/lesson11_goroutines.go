// Lesson 11: Goroutines, channels and select.
//
// A goroutine is a function running concurrently with the rest of the program:
// write go f(x). Goroutines are very cheap (thousands are normal) and the
// runtime multiplexes them over the operating system's threads.
//
// Go's advice: "Do not communicate by sharing memory; share memory by
// communicating." The tool is the channel, a typed pipe between goroutines.
//
//   - ch := make(chan int) is unbuffered: a send waits until someone receives
//     (and the other way round), so it also synchronizes. make(chan int, 3)
//     buffers up to three values.
//   - v := <-ch receives; ch <- v sends; close(ch) says "no more values". A
//     receive from a closed channel gives the zero value at once (v, ok :=
//     <-ch tells you ok = false), and range ch loops until the channel is
//     closed. Only the sender closes, and sending on a closed channel panics.
//   - select waits on several channel operations and runs the one that is ready
//     (a random one if several are). A default case makes it non-blocking, and
//     time.After makes a timeout.
//   - When main returns the program ends, goroutines or not: wait for them
//     (a channel here, a WaitGroup in the next lesson).
//   - A goroutine that blocks forever leaks. Always know how each one stops.
//   - Channel directions in types: chan<- int only sends, <-chan int only receives.
package main

import (
	"fmt"
	"time"
)

func producer(n int) <-chan int {
	out := make(chan int)
	go func() {
		defer close(out)
		for i := 1; i <= n; i++ {
			out <- i
		}
	}()
	return out
}

func square(in <-chan int) <-chan int {
	out := make(chan int)
	go func() {
		defer close(out)
		for v := range in {
			out <- v * v
		}
	}()
	return out
}

func main() {
	fmt.Println("== a goroutine and a channel ==")
	done := make(chan string)
	go func() {
		done <- "hello from a goroutine"
	}()
	fmt.Println(<-done) // waits for the message

	fmt.Println("== a pipeline ==")
	for v := range square(producer(5)) {
		fmt.Print(v, " ")
	}
	fmt.Println()

	fmt.Println("== buffered ==")
	buf := make(chan string, 2)
	buf <- "a"
	buf <- "b" // would block if the buffer were full
	close(buf)
	for s := range buf {
		fmt.Print(s, " ")
	}
	v, ok := <-buf
	fmt.Printf("| closed: %q %v\n", v, ok)

	fmt.Println("== select ==")
	fast, slow := make(chan string), make(chan string)
	go func() { time.Sleep(10 * time.Millisecond); fast <- "fast" }()
	go func() { time.Sleep(500 * time.Millisecond); slow <- "slow" }()
	select {
	case m := <-fast:
		fmt.Println("got", m)
	case m := <-slow:
		fmt.Println("got", m)
	}
	select {
	case m := <-slow:
		fmt.Println("got", m)
	case <-time.After(20 * time.Millisecond):
		fmt.Println("timeout")
	}
	nothing := make(chan int)
	select {
	case <-nothing:
	default:
		fmt.Println("nothing ready")
	}

	fmt.Println("== exercises ==")
	fmt.Println("Squares:", Squares(5))
	fmt.Println("Merge:", Merge(producer(3), producer(2)))
	fmt.Println("FirstOf:", FirstOf(make(chan string), func() <-chan string { c := make(chan string, 1); c <- "x"; return c }()))
	fmt.Println("Collect:", Collect(producer(4), 2))
}

// ---- Exercises -----------------------------------------------------------------

// Squares returns the squares of 1..n, computed by the pipeline above:
// send the numbers through producer and square and collect what comes out.
//
// Exercise 1: range over the channel returned by square(producer(n)).
func Squares(n int) []int {
	var out []int
	for v := range square(producer(n)) {
		out = append(out, v)
	}
	return out
}

// Merge reads both channels until they are closed and returns the sum of all
// the values. (The order of arrival does not matter for a sum.)
//
// Exercise 2: select in a loop; a closed channel is set to nil so it never
// fires again, and the loop ends when both are nil.
func Merge(a, b <-chan int) int {
	sum := 0
	for a != nil || b != nil {
		select {
		case v, ok := <-a:
			if !ok {
				a = nil
				continue
			}
			sum += v
		case v, ok := <-b:
			if !ok {
				b = nil
				continue
			}
			sum += v
		}
	}
	return sum
}

// FirstOf returns the first value that arrives on either channel.
//
// Exercise 3: a select with two receive cases.
func FirstOf(a, b <-chan string) string {
	select {
	case v := <-a:
		return v
	case v := <-b:
		return v
	}
}

// Collect receives n values from in and returns them. If the channel closes
// earlier it returns what it got.
//
// Exercise 4: a loop with the two-value receive.
func Collect(in <-chan int, n int) []int {
	var out []int
	for len(out) < n {
		v, ok := <-in
		if !ok {
			break
		}
		out = append(out, v)
	}
	return out
}
