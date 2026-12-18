// Lesson 12: sync, atomic and context.
//
// Channels are not the only tool. When goroutines share data, protect it:
//
//   - sync.WaitGroup waits for a group of goroutines: Add before starting them,
//     Done in each (usually deferred), Wait to block until all are done.
//   - sync.Mutex lets one goroutine at a time into a critical section: Lock,
//     then defer Unlock. sync.RWMutex allows many readers or one writer.
//     Never copy a mutex after first use: keep it in a struct used by pointer.
//   - sync.Once runs a function exactly once, however many goroutines ask.
//   - sync/atomic has lock-free counters (atomic.Int64) for simple cases.
//   - A data race (two goroutines touch the same memory, one writes, no
//     synchronization) is a bug with unpredictable results. Run tests with
//     go test -race to find them.
//   - context.Context carries a cancellation signal, a deadline and a few
//     request values down a call tree. context.WithCancel, WithTimeout and
//     WithDeadline give a derived context and a cancel function (always call
//     it, usually with defer). A function that may take long takes ctx as its
//     first parameter and watches ctx.Done(); ctx.Err() says why it ended
//     (context.Canceled or context.DeadlineExceeded).
package main

import (
	"context"
	"fmt"
	"sync"
	"sync/atomic"
	"time"
)

// SafeCounter is a counter several goroutines may use.
type SafeCounter struct {
	mu sync.Mutex
	n  map[string]int
}

func NewSafeCounter() *SafeCounter { return &SafeCounter{n: map[string]int{}} }

func (c *SafeCounter) Inc(key string) {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.n[key]++
}

func (c *SafeCounter) Get(key string) int {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.n[key]
}

func main() {
	fmt.Println("== WaitGroup and Mutex ==")
	var wg sync.WaitGroup
	counter := NewSafeCounter()
	for i := 0; i < 50; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			counter.Inc("hits")
		}()
	}
	wg.Wait()
	fmt.Println("hits:", counter.Get("hits"))

	fmt.Println("== atomic ==")
	var total atomic.Int64
	for i := 1; i <= 10; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			total.Add(int64(i)) // Go 1.22: i is new in every iteration
		}()
	}
	wg.Wait()
	fmt.Println("total:", total.Load())

	fmt.Println("== Once ==")
	var once sync.Once
	for i := 0; i < 3; i++ {
		once.Do(func() { fmt.Println("initialized once") })
	}

	fmt.Println("== context ==")
	ctx, cancel := context.WithCancel(context.Background())
	stopped := make(chan struct{})
	go func() {
		defer close(stopped)
		<-ctx.Done()
		fmt.Println("worker sees:", ctx.Err())
	}()
	cancel()
	<-stopped

	ctx2, cancel2 := context.WithTimeout(context.Background(), 20*time.Millisecond)
	defer cancel2()
	select {
	case <-time.After(time.Second):
		fmt.Println("finished")
	case <-ctx2.Done():
		fmt.Println("gave up:", ctx2.Err())
	}
	type key string
	ctx3 := context.WithValue(context.Background(), key("user"), "ann")
	fmt.Println("value:", ctx3.Value(key("user")))

	fmt.Println("== exercises ==")
	fmt.Println("ParallelSum:", ParallelSum([]int{1, 2, 3, 4, 5, 6, 7, 8, 9, 10}, 3))
	cache := NewLazy(func() int { fmt.Println("computing..."); return 42 })
	fmt.Println("Lazy:", cache.Get(), cache.Get())
	fmt.Println("Sleep canceled:", SleepOrCancel(canceled(), time.Hour))
	fmt.Println("Sleep done:", SleepOrCancel(context.Background(), time.Millisecond))
}

func canceled() context.Context {
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	return ctx
}

// ---- Exercises -----------------------------------------------------------------

// ParallelSum adds up nums by splitting them into `parts` chunks that goroutines
// add independently; the partial sums are combined with a mutex or by writing
// each into its own slot of a slice. parts is at least 1.
//
// Exercise 1: WaitGroup; give each goroutine its own chunk and its own result.
func ParallelSum(nums []int, parts int) int {
	results := make([]int, parts)
	size := (len(nums) + parts - 1) / parts
	var wg sync.WaitGroup
	for p := 0; p < parts; p++ {
		lo, hi := p*size, min((p+1)*size, len(nums))
		if lo >= hi {
			continue
		}
		wg.Add(1)
		go func() {
			defer wg.Done()
			for _, n := range nums[lo:hi] {
				results[p] += n
			}
		}()
	}
	wg.Wait()
	total := 0
	for _, r := range results {
		total += r
	}
	return total
}

// Lazy computes its value on the first Get, once, even when many goroutines
// call Get at the same moment; later calls return the same value.
type Lazy struct {
	once sync.Once
	fn   func() int
	val  int
}

func NewLazy(fn func() int) *Lazy { return &Lazy{fn: fn} }

// Get returns the value.
//
// Exercise 2: sync.Once.
func (l *Lazy) Get() int {
	l.once.Do(func() { l.val = l.fn() })
	return l.val
}

// SleepOrCancel waits for d, or until ctx is done, whichever is first. It
// returns nil after a full wait and ctx.Err() when the context ended it.
//
// Exercise 3: select on ctx.Done() and time.After(d).
func SleepOrCancel(ctx context.Context, d time.Duration) error {
	select {
	case <-time.After(d):
		return nil
	case <-ctx.Done():
		return ctx.Err()
	}
}
