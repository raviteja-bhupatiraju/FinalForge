package store

import (
	"example.com/kitchen/shapes"
)

type Store interface {
	Get(id int) (shapes.Shape, error)
	Put(s shapes.Shape) error
}

type memStore struct {
	data  map[int]shapes.Shape
	order []shapes.Shape
	cache *Cache
}

type Cache struct {
	mu    sync_Mutex
	items map[string]*entry
}

type sync_Mutex struct{}

type entry struct {
	val shapes.Shape
	ttl int
}

func NewStore() Store { return &memStore{} }

func (m *memStore) Get(id int) (shapes.Shape, error) { return m.data[id], nil }
func (m *memStore) Put(s shapes.Shape) error         { return nil }
func (m *memStore) evict(c *Cache)                   {}
