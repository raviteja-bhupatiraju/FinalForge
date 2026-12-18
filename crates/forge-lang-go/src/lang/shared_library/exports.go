package main

/*
#include <stdint.h>
#include <stdlib.h>

// The plain C struct of the ABI (same layout as in include/$ID.h).
typedef struct { double min, max, mean; } $ID_Stats;
*/
import "C"

import (
	"runtime/cgo"
	"unsafe"
)

// The C ABI of the library. Rules that keep it safe (see the cgo documentation):
//   - Go memory is never handed to C: strings and handles are allocated with C.malloc.
//   - C memory passed in is only used during the call, never stored (view copies nothing,
//     so the slice must not outlive the function).
//   - A function that can be called from any thread must not touch unsynchronized state.

// view is the n elements at p as a slice, without copying; nil for a null pointer.
func view[T any](p *T, n C.size_t) []T {
	if p == nil || n == 0 {
		return nil
	}
	return unsafe.Slice(p, int(n))
}

//export $ID_version
func $ID_version() uint32 { return 1 }

//export $ID_add
func $ID_add(a, b int64) int64 { return Add(a, b) }

//export $ID_fib
func $ID_fib(n uint32) uint64 { return Fib(n) }

//export $ID_checksum
func $ID_checksum(data *C.uint8_t, length C.size_t) uint32 {
	return Adler32(view((*byte)(unsafe.Pointer(data)), length))
}

//export $ID_word_count
func $ID_word_count(utf8 *C.char, length C.size_t) C.size_t {
	return C.size_t(WordCount(view((*byte)(unsafe.Pointer(utf8)), length)))
}

//export $ID_stats
func $ID_stats(values *C.double, count C.size_t, out *C.$ID_Stats) C.int {
	if values == nil || out == nil {
		return 2
	}
	s, ok := Summarize(view((*float64)(unsafe.Pointer(values)), count))
	if !ok {
		return 1
	}
	out.min, out.max, out.mean = C.double(s.Min), C.double(s.Max), C.double(s.Mean)
	return 0
}

// A counter handle is a C allocation holding a runtime/cgo.Handle: the C side gets a
// real C pointer, and the Go *Counter stays in Go memory, reachable through the handle.

//export $ID_counter_new
func $ID_counter_new(start int64) unsafe.Pointer {
	cell := (*C.uintptr_t)(C.malloc(C.size_t(unsafe.Sizeof(C.uintptr_t(0)))))
	if cell == nil {
		return nil
	}
	*cell = C.uintptr_t(cgo.NewHandle(NewCounter(start)))
	return unsafe.Pointer(cell)
}

//export $ID_counter_next
func $ID_counter_next(counter unsafe.Pointer) int64 {
	if counter == nil {
		return 0
	}
	return cgo.Handle(*(*C.uintptr_t)(counter)).Value().(*Counter).Next()
}

//export $ID_counter_free
func $ID_counter_free(counter unsafe.Pointer) {
	if counter == nil {
		return
	}
	cgo.Handle(*(*C.uintptr_t)(counter)).Delete()
	C.free(counter)
}

//export $ID_greet
func $ID_greet(name *C.char) *C.char {
	who := "world"
	if name != nil {
		who = C.GoString(name)
	}
	return C.CString(Greeting(who)) // malloc'd: released by $ID_string_free
}

//export $ID_string_free
func $ID_string_free(s *C.char) {
	C.free(unsafe.Pointer(s))
}
