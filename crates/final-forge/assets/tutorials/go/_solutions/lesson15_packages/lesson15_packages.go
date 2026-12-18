// Lesson 15: Modules and packages - several packages in one module.
//
// A package is a folder of .go files with the same package clause. A module is
// a tree of packages with a go.mod file at its root; this whole tour is one
// module (open go.mod: "module gotour", and the Go version). Import paths are
// the module path plus the folder, so this lesson's helper package is
// "gotour/lessons/lesson15_packages/geometry".
//
// This lesson is the first with more than one package: look in its folder at
// geometry/ and internal/ids/.
//
//   - Exported names start with an upper-case letter; everything else is private
//     to its package. There is no public/private keyword.
//   - Importing a package runs its init functions (after the packages it
//     imports in turn), then main starts. Import cycles are not allowed.
//   - A folder named internal can be imported only from the parent of internal
//     and below.
//   - go mod init <path> makes a go.mod. go get <module>@<version> adds a
//     dependency, go mod tidy adds what the code imports and drops the rest,
//     go.sum records checksums of the dependencies (commit it), go list -m all
//     shows the module graph, go mod vendor copies the dependencies into
//     vendor/. A replace directive points a module at a local folder.
//   - A major version 2 or above is part of the module path: example.com/m/v2.
//   - Several modules developed together can be tied with a go.work file
//     (go work init ./a ./b): then the IDE and the go command see them as one
//     workspace, without replace directives.
//   - A package main is a program; any other name is a library. Package names are
//     short, lower case, and not repeated in the names ("geometry.Point", not
//     "geometry.GeometryPoint").
package main

import (
	"fmt"
	"runtime/debug"

	"gotour/lessons/lesson15_packages/geometry"
	"gotour/lessons/lesson15_packages/internal/ids"
)

func main() {
	fmt.Println("== using a package ==")
	a, b := geometry.Point{X: 0, Y: 0}, geometry.Point{X: 3, Y: 4}
	fmt.Println(a, b, geometry.Distance(a, b))
	fmt.Println(geometry.Origin == a)
	fmt.Println("init ran in:", geometry.Registered())
	// geometry.helper() would not compile: helper is private.

	fmt.Println("== an internal package ==")
	seq := ids.NewSequence("item")
	fmt.Println(seq.Next(), seq.Next())

	fmt.Println("== the module ==")
	if info, ok := debug.ReadBuildInfo(); ok {
		fmt.Println("module:", info.Main.Path)
	}

	fmt.Println("== exercises ==")
	square := geometry.Polygon{{X: 0, Y: 0}, {X: 4, Y: 0}, {X: 4, Y: 4}, {X: 0, Y: 4}}
	fmt.Println("Centroid:", Centroid(square))
	fmt.Println("Longest side:", LongestSide(square))
	fmt.Println("Label:", Label(ids.NewSequence("pt"), a, b))
}

// ---- Exercises -----------------------------------------------------------------

// Centroid is the average of the corners of the polygon (the origin for no
// corners).
//
// Exercise 1: use the exported type geometry.Point from this package.
func Centroid(pg geometry.Polygon) geometry.Point {
	if len(pg) == 0 {
		return geometry.Origin
	}
	var sx, sy float64
	for _, p := range pg {
		sx += p.X
		sy += p.Y
	}
	n := float64(len(pg))
	return geometry.Point{X: sx / n, Y: sy / n}
}

// LongestSide returns the length of the longest side of the (closed) polygon.
//
// Exercise 2: geometry.Distance and the index (i+1)%len(pg) closes the shape.
func LongestSide(pg geometry.Polygon) float64 {
	longest := 0.0
	for i, p := range pg {
		longest = max(longest, geometry.Distance(p, pg[(i+1)%len(pg)]))
	}
	return longest
}

// Label names each point with the next id of the sequence and returns
// "id=(x, y)" strings, one per point.
//
// Exercise 3: combine the two packages.
func Label(seq *ids.Sequence, points ...geometry.Point) []string {
	out := make([]string, 0, len(points))
	for _, p := range points {
		out = append(out, seq.Next()+"="+p.String())
	}
	return out
}
