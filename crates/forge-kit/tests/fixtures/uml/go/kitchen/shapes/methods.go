package shapes

func (c *Circle) Area() float64      { return 3.14 * c.Radius * c.Radius }
func (c Circle) Perimeter() float64  { return 2 * 3.14 * c.Radius }
func (r Rect) Area() float64         { return r.W * r.H }
func (r *Rect) Perimeter() float64   { return 2 * (r.W + r.H) }
func (r *Rect) Resize(by Point) Rect { return *r }
func (k Kind) String() string        { return "k" }
func (l *List[T]) Push(v T)          {}
func (l *List[T]) Each(f func(T))    {}
func (p Pair[K, V]) Swap() Pair[V, K] { return Pair[V, K]{} }
func (s *Style) reset()              {}

func Sum[N Number](xs []N) N {
	var t N
	return t
}

func NewCircle(r float64) *Circle { return &Circle{Radius: r} }
