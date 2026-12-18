// Lesson 05: Arrays, slices and maps.
//
//   - An array has a fixed length that is part of its type: [3]int and [4]int
//     are different types. Arrays are values; assigning one copies it.
//   - A slice ([]int) is a view onto an array: a pointer, a length and a
//     capacity. Slices are what you use in practice. make([]int, n, c)
//     creates one; append adds elements and may allocate a bigger array;
//     s[i:j] reslices without copying, so two slices can share memory - the
//     classic Go surprise, shown below.
//   - A map (map[string]int) is a hash table. Reading a missing key gives the
//     zero value; v, ok := m[k] tells them apart. Maps are not safe for
//     concurrent writes (lesson 12), and range visits them in random order,
//     so sort the keys when the order matters.
//   - nil slices and maps are fine to read and (for slices) to append to;
//     writing to a nil map panics.
//   - len, cap, copy, delete, clear, min and max are builtins; the slices and
//     maps packages of the standard library add Sort, Contains, Index,
//     Reverse, Keys and more.
package main

import (
	"fmt"
	"maps"
	"slices"
	"sort"
	"strings"
)

func main() {
	fmt.Println("== arrays ==")
	var a [3]int
	b := [...]string{"x", "y", "z"} // the compiler counts
	a[1] = 5
	c := a // a copy
	c[0] = 9
	fmt.Println(a, c, len(b), b)

	fmt.Println("== slices ==")
	s := []int{1, 2, 3}
	s = append(s, 4, 5)
	fmt.Println(s, len(s), s[1:3], s[:2], s[3:])
	t := s[1:3] // shares the array of s
	t[0] = 99
	fmt.Println("s after t[0] = 99:", s)
	t = append(t, 100) // there is capacity left: this overwrites s[3]!
	fmt.Println("s after append:", s)
	u := slices.Clone(s) // an independent copy
	u[0] = -1
	fmt.Println(s[0], u[0])
	grid := make([][]int, 3)
	for i := range grid {
		grid[i] = make([]int, 3)
		grid[i][i] = 1
	}
	fmt.Println(grid)
	var nothing []int
	fmt.Println(nothing == nil, len(nothing), append(nothing, 1))
	words := []string{"pear", "apple", "fig"}
	slices.Sort(words)
	fmt.Println(words, slices.Contains(words, "fig"), slices.Index(words, "pear"))
	s = slices.Delete(s, 0, 2)
	fmt.Println(s)

	fmt.Println("== maps ==")
	ages := map[string]int{"ann": 31, "bob": 25}
	ages["cy"] = 40
	delete(ages, "bob")
	v, ok := ages["bob"]
	fmt.Println(v, ok, len(ages), ages["ann"])
	keys := slices.Sorted(maps.Keys(ages)) // range order is random: sort
	fmt.Println(keys)
	for _, k := range keys {
		fmt.Printf("%s=%d ", k, ages[k])
	}
	fmt.Println()
	set := map[string]struct{}{"a": {}, "b": {}} // a set: struct{} takes no space
	_, has := set["a"]
	fmt.Println(has, len(set))
	// Sorting a slice by your own rule:
	people := []struct {
		Name string
		Age  int
	}{{"cy", 40}, {"ann", 31}, {"bob", 25}}
	sort.Slice(people, func(i, j int) bool { return people[i].Age < people[j].Age })
	fmt.Println(people)

	fmt.Println("== exercises ==")
	fmt.Println("Reverse:", Reverse([]int{1, 2, 3, 4}))
	fmt.Println("Unique:", Unique([]string{"b", "a", "b", "c", "a"}))
	counts := WordCount("the cat and the hat and the bat")
	fmt.Println("WordCount:", FormatCounts(counts))
}

// ---- Exercises -----------------------------------------------------------------

// Reverse returns a new slice with the elements of s in the opposite order;
// s itself must stay as it was.
//
// Exercise 1: make a slice of the same length and fill it.
func Reverse(s []int) []int {
	out := make([]int, len(s))
	for i, v := range s {
		out[len(s)-1-i] = v
	}
	return out
}

// Unique returns the distinct strings of s, each once, in the order they
// first appear.
//
// Exercise 2: remember what you have seen in a map used as a set.
func Unique(s []string) []string {
	seen := map[string]bool{}
	var out []string
	for _, v := range s {
		if !seen[v] {
			seen[v] = true
			out = append(out, v)
		}
	}
	return out
}

// WordCount counts how often every word of text appears; words are separated
// by white space (strings.Fields) and compared as they are.
//
// Exercise 3: a map from string to int; a missing key reads as 0.
func WordCount(text string) map[string]int {
	counts := map[string]int{}
	for _, w := range strings.Fields(text) {
		counts[w]++
	}
	return counts
}

// FormatCounts writes a map the same way every time, as "word:n" pairs
// sorted by word and separated by spaces (a helper, not an exercise).
func FormatCounts(m map[string]int) string {
	var parts []string
	for _, k := range slices.Sorted(maps.Keys(m)) {
		parts = append(parts, fmt.Sprintf("%s:%d", k, m[k]))
	}
	return strings.Join(parts, " ")
}
