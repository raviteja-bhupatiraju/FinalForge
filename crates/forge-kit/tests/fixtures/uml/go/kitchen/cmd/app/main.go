package main

import (
	"example.com/kitchen/internal/store"
	"example.com/kitchen/shapes"
)

type app struct {
	st  store.Store
	cur shapes.Shape
}

func main() {
	_ = app{}
}
