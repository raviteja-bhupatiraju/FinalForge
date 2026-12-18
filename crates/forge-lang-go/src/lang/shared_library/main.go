// This package is built as a C shared library (go build -buildmode=c-shared):
// the exported C functions are in exports.go, the Go code behind them in logic.go.
// A c-shared build needs a main package with a main function, which is never called.
package main

func main() {}
