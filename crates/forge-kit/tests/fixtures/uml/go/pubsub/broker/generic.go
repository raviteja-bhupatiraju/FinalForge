package broker

import "sync"

// Set is a generic set.
type Set[T comparable] map[T]struct{}

type Result[T any] struct {
	Val T
	Err error
}

type Cache[K comparable, V any] struct {
	mu    sync.Mutex
	data  map[K]*entry[K, V]
	order []K
	cap   int
}

type entry[K comparable, V any] struct {
	key K
	val V
}

type Ordered interface {
	~int | ~int64 | ~float64 | ~string
}

type Cloner[T any] interface {
	Clone() T
}

func (s Set[T]) Add(v T)            { s[v] = struct{}{} }
func (c *Cache[K, V]) Get(k K) (V, bool) { var z V; return z, false }
func (c *Cache[K, V]) Put(k K, v V)      {}

func Max[T Ordered](a, b T) T { if a > b { return a }; return b }
