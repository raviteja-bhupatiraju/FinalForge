package shapes

import (
	"fmt"
	"io"
	"sync"
)

// Shape is satisfied implicitly by Circle and Rect.
type Shape interface {
	Area() float64
	Perimeter() float64
}

type Named interface {
	Name() string
}

// NamedShape embeds two interfaces.
type NamedShape interface {
	Shape
	Named
	fmt.Stringer
}

type Closer interface {
	io.Closer
	Flush() error
}

type Number interface {
	~int | ~int64 | ~float64
}

type Base struct {
	ID   int
	name string
}

func (b Base) Name() string { return b.name }

type Circle struct {
	Base
	sync.Mutex
	Radius float64
	Center *Point
	Tags   []string
	Meta   map[string]*Style
	Done   chan struct{}
	Out    chan<- Event
	hooks  []func(Event) error
	cb     func(int) int
}

type Rect struct {
	*Base
	W, H  float64
	Style Style
	Pts   [4]Point
	Kids  []*Rect
}

type Point struct{ X, Y float64 }

type Style struct {
	Color string
	Width int
}

type Event struct {
	Kind string
	Src  Shape
}

type Handler func(e Event) error

type Kind int

const (
	KindA Kind = iota
	KindB
	KindC
)

type Celsius float64
type Pair[K comparable, V any] struct {
	Key K
	Val V
}
type List[T any] struct {
	items []T
	head  *node[T]
}
type node[T any] struct {
	val  T
	next *node[T]
}
type Alias = Point
type Matrix [][]float64
type Registry map[string]Shape
