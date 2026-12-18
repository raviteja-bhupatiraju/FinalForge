// Lesson 06: Strings, runes and fmt.
//
//   - A string is an immutable sequence of bytes, by convention UTF-8 text.
//     len(s) counts bytes, not characters; s[i] is a byte.
//   - A rune is a Unicode code point (an int32, written 'a' or 'é').
//     for i, r := range s decodes the string into runes and gives the byte
//     index of each; []rune(s) converts to a slice of them.
//   - Strings are compared with ==, joined with +, and sliced with s[i:j]
//     (byte offsets: slicing in the middle of a character gives broken text).
//   - The strings package has the tools: Split, Join, Fields, Contains,
//     HasPrefix, Replace, ToUpper, TrimSpace, Index, Repeat, Map...
//     strings.Builder builds a string without copying on every +=.
//   - strconv converts to and from numbers: Atoi, Itoa, ParseFloat, Quote.
//   - fmt formats: %v (default), %+v (struct with field names), %#v (Go
//     syntax), %T, %d, %x, %08.3f, %q, %c, %U, %-10s, %*d, %%.
package main

import (
	"fmt"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"
)

func main() {
	fmt.Println("== bytes and runes ==")
	s := "héllo, 世界"
	fmt.Println(len(s), utf8.RuneCountInString(s), len([]rune(s)))
	for i, r := range "aé世" {
		fmt.Printf("%d:%c(%U, %d bytes) ", i, r, r, utf8.RuneLen(r))
	}
	fmt.Println()
	fmt.Println(s[0], s[:1], string(s[0]), strings.ToUpper(s))
	r := []rune(s)
	r[0] = 'H'
	fmt.Println(string(r))

	fmt.Println("== strings package ==")
	csv := " red, green ,blue "
	for _, part := range strings.Split(csv, ",") {
		fmt.Printf("[%s] ", strings.TrimSpace(part))
	}
	fmt.Println()
	fmt.Println(strings.Fields("  many   spaces here "), strings.Join([]string{"a", "b", "c"}, "-"))
	fmt.Println(strings.Contains("seafood", "foo"), strings.HasPrefix("golang", "go"), strings.Index("chicken", "ken"))
	fmt.Println(strings.Replace("oink oink oink", "k", "ky", 2))
	fmt.Println(strings.Map(func(r rune) rune {
		if unicode.IsDigit(r) {
			return '#'
		}
		return r
	}, "room 101"))
	var sb strings.Builder
	for i := 0; i < 3; i++ {
		fmt.Fprintf(&sb, "[%d]", i)
	}
	fmt.Println(sb.String())
	raw := `a raw string keeps \n and "quotes" as they are`
	fmt.Println(raw)

	fmt.Println("== strconv ==")
	n, err := strconv.Atoi("42")
	fmt.Println(n+1, err)
	_, err = strconv.Atoi("4x2")
	fmt.Println(err)
	fmt.Println(strconv.Itoa(7)+"!", strconv.Quote("hi\n"), strconv.FormatInt(255, 2))

	fmt.Println("== fmt verbs ==")
	type point struct {
		X, Y int
		Name string
	}
	p := point{1, 2, "p"}
	fmt.Printf("%v | %+v | %#v | %T\n", p, p, p, p)
	fmt.Printf("%5d|%-5d|%05d|%x|%X|%o|%b\n", 42, 42, 42, 255, 255, 8, 5)
	fmt.Printf("%8.3f|%e|%g\n", 3.14159, 1234.5678, 0.000001)
	fmt.Printf("%q %v %s %c %U\n", 'x', 'x', "str", 0x4e16, 0x4e16)
	fmt.Printf("%v %v %v\n", []string{"a"}, map[string]int{"k": 1}, &p)
	fmt.Printf("100%%\n")

	fmt.Println("== exercises ==")
	fmt.Println("ReverseString:", ReverseString("héllo, 世界"))
	fmt.Println("IsPalindrome:", IsPalindrome("A man, a plan, a canal: Panama"), IsPalindrome("Gopher"))
	fmt.Println("Initials:", Initials("grace brewster hopper"))
}

// ---- Exercises -----------------------------------------------------------------

// ReverseString reverses s by characters, not by bytes ("世界" gives "界世").
//
// Exercise 1: convert to []rune, swap, convert back.
func ReverseString(s string) string {
	r := []rune(s)
	for i, j := 0, len(r)-1; i < j; i, j = i+1, j-1 {
		r[i], r[j] = r[j], r[i]
	}
	return string(r)
}

// IsPalindrome reports whether s reads the same backwards when only letters
// and digits are looked at and case is ignored.
//
// Exercise 2: unicode.IsLetter, unicode.IsDigit and unicode.ToLower help.
func IsPalindrome(s string) bool {
	var clean []rune
	for _, r := range s {
		if unicode.IsLetter(r) || unicode.IsDigit(r) {
			clean = append(clean, unicode.ToLower(r))
		}
	}
	for i, j := 0, len(clean)-1; i < j; i, j = i+1, j-1 {
		if clean[i] != clean[j] {
			return false
		}
	}
	return true
}

// Initials returns the upper-case first letters of the words of name:
// "grace brewster hopper" gives "GBH".
//
// Exercise 3: strings.Fields splits on white space; take the first rune.
func Initials(name string) string {
	var sb strings.Builder
	for _, w := range strings.Fields(name) {
		r, _ := utf8.DecodeRuneInString(w)
		sb.WriteRune(unicode.ToUpper(r))
	}
	return sb.String()
}
