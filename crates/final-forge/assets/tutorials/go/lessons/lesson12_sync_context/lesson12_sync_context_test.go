package main

import (
	"context"
	"errors"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"gotour/internal/tour"
)

func TestSafeCounterHasNoRaces(t *testing.T) {
	c := NewSafeCounter()
	var wg sync.WaitGroup
	for i := 0; i < 100; i++ {
		wg.Add(1)
		go func() { defer wg.Done(); c.Inc("k") }()
	}
	wg.Wait()
	if c.Get("k") != 100 {
		t.Errorf("Get = %d", c.Get("k"))
	}
}

func TestParallelSum(t *testing.T) {
	tour.Exercise(t)
	nums := make([]int, 1001)
	for i := range nums {
		nums[i] = i
	}
	for _, parts := range []int{1, 3, 8, 2000} {
		if got := ParallelSum(nums, parts); got != 500500 {
			t.Errorf("ParallelSum(parts=%d) = %d, want 500500", parts, got)
		}
	}
	if ParallelSum(nil, 4) != 0 {
		t.Error("ParallelSum(nil) must be 0")
	}
}

func TestLazyComputesOnce(t *testing.T) {
	tour.Exercise(t)
	var calls atomic.Int32
	l := NewLazy(func() int { calls.Add(1); return 7 })
	var wg sync.WaitGroup
	for i := 0; i < 20; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if l.Get() != 7 {
				t.Error("wrong value")
			}
		}()
	}
	wg.Wait()
	if calls.Load() != 1 {
		t.Errorf("fn ran %d times, want 1", calls.Load())
	}
}

func TestSleepOrCancel(t *testing.T) {
	tour.Exercise(t)
	if err := SleepOrCancel(context.Background(), time.Millisecond); err != nil {
		t.Errorf("full wait returned %v", err)
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	start := time.Now()
	if err := SleepOrCancel(ctx, time.Hour); !errors.Is(err, context.Canceled) {
		t.Errorf("canceled wait returned %v", err)
	}
	if time.Since(start) > time.Second {
		t.Error("cancel must end the wait at once")
	}
	ctx2, cancel2 := context.WithTimeout(context.Background(), 5*time.Millisecond)
	defer cancel2()
	if err := SleepOrCancel(ctx2, time.Hour); !errors.Is(err, context.DeadlineExceeded) {
		t.Errorf("timeout returned %v", err)
	}
}
