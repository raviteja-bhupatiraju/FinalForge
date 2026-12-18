// Lesson 18: Capstone - a concurrent word-frequency service.
//
// This last lesson puts the tour together in one small program that analyses
// texts: it splits them among worker goroutines (lessons 11 and 12), counts
// words with maps and strings (5 and 6), uses a generic helper (13), returns
// wrapped errors and honors a context (9 and 12), writes the result as JSON
// (16) and serves it over HTTP, which the program then calls itself (17).
//
// Read main first, then the exercises. Four of the building blocks are yours
// to write; the rest is given. When every check passes you have used most of
// the language, and the standard library has no more surprises than these
// few packages.
//
// Where to go next:
//
//   - Effective Go and the Go specification (go.dev/doc/effective_go, go.dev/ref/spec)
//   - the standard library: log/slog (structured logging), database/sql,
//     html/template, os/exec, flag, embed, iter (range over functions)
//   - tools: go vet, gofmt, staticcheck, gopls (the IDE already runs it), the
//     race detector (go test -race), pprof (go tool pprof), go generate
//   - the module ecosystem: pkg.go.dev, go get, go work for multi-module setups
package main

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"sort"
	"strings"
	"sync"
	"unicode"
)

// Entry is a word and how often it occurs.
type Entry struct {
	Word  string `json:"word"`
	Count int    `json:"count"`
}

// Report is the result of an analysis.
type Report struct {
	Total  int     `json:"total"`
	Unique int     `json:"unique"`
	Top    []Entry `json:"top"`
}

// Tokenize splits text into lower-case words made of letters and apostrophes.
func Tokenize(text string) []string {
	return strings.FieldsFunc(strings.ToLower(text), func(r rune) bool {
		return !unicode.IsLetter(r) && r != '\''
	})
}

// countOne counts the words of one text.
func countOne(text string) map[string]int {
	counts := map[string]int{}
	for _, w := range Tokenize(text) {
		counts[w]++
	}
	return counts
}

var sampleTexts = []string{
	"The quick brown fox jumps over the lazy dog.",
	"The dog barks; the fox runs away. The end of the dog's day.",
	"A fox is quick, a dog is lazy, and the day is long.",
	"Quick, quick, said the fox to the dog.",
	"Go is expressive, concise, clean and efficient.",
}

// Handler serves the report of texts as JSON.
func Handler(texts []string) http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /report", func(w http.ResponseWriter, r *http.Request) {
		rep, err := Analyze(r.Context(), texts, 3, 5)
		if err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		json.NewEncoder(w).Encode(rep)
	})
	return mux
}

func main() {
	fmt.Println("== chunks (generic) ==")
	fmt.Println(Chunk([]int{1, 2, 3, 4, 5}, 2), Chunk([]string{"a", "b"}, 5), len(Chunk([]int(nil), 3)))

	fmt.Println("== counting ==")
	counts := CountParallel(sampleTexts, 3)
	fmt.Println("distinct words:", len(counts), "| the:", counts["the"], "| fox:", counts["fox"])

	fmt.Println("== top words ==")
	for _, e := range TopN(counts, 5) {
		fmt.Printf("%-6s %d\n", e.Word, e.Count)
	}

	fmt.Println("== analysis ==")
	rep, err := Analyze(context.Background(), sampleTexts, 4, 3)
	fmt.Printf("%+v %v\n", rep, err)
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	_, err = Analyze(ctx, sampleTexts, 4, 3)
	fmt.Println("canceled:", err)

	fmt.Println("== served as JSON ==")
	srv := httptest.NewServer(Handler(sampleTexts))
	defer srv.Close()
	resp, err := http.Get(srv.URL + "/report")
	if err != nil {
		fmt.Println(err)
		return
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	fmt.Print(resp.StatusCode, " ", string(body))
}

// ---- Exercises -----------------------------------------------------------------

// Chunk splits s into consecutive pieces of at most size elements (the last
// may be shorter): Chunk([1 2 3 4 5], 2) is [[1 2] [3 4] [5]]. A size below 1
// counts as 1. Chunk of an empty slice is empty.
//
// Exercise 1: a generic function (lesson 13) and slicing (lesson 5).
func Chunk[T any](s []T, size int) [][]T {
	size = max(size, 1)
	var out [][]T
	for len(s) > 0 {
		n := min(size, len(s))
		out = append(out, s[:n])
		s = s[n:]
	}
	return out
}

// CountParallel counts the words of all the texts with `workers` goroutines
// and returns the merged counts. Each worker takes texts from a channel,
// counts them with countOne and sends its partial map on a results channel;
// the function merges the maps as they arrive. workers is at least 1.
//
// Exercise 2: channels, goroutines and a WaitGroup (lessons 11 and 12). The
// results channel must be closed once every worker has finished.
func CountParallel(texts []string, workers int) map[string]int {
	workers = max(workers, 1)
	jobs := make(chan string)
	results := make(chan map[string]int)
	var wg sync.WaitGroup
	for i := 0; i < workers; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for text := range jobs {
				results <- countOne(text)
			}
		}()
	}
	go func() {
		for _, t := range texts {
			jobs <- t
		}
		close(jobs)
		wg.Wait()
		close(results)
	}()
	total := map[string]int{}
	for part := range results {
		for w, n := range part {
			total[w] += n
		}
	}
	return total
}

// TopN returns the n most frequent words, the most frequent first; words with
// the same count are ordered alphabetically. Fewer than n words give them all.
//
// Exercise 3: build a slice of Entry and sort.Slice it (lesson 5).
func TopN(counts map[string]int, n int) []Entry {
	entries := make([]Entry, 0, len(counts))
	for w, c := range counts {
		entries = append(entries, Entry{w, c})
	}
	sort.Slice(entries, func(i, j int) bool {
		if entries[i].Count != entries[j].Count {
			return entries[i].Count > entries[j].Count
		}
		return entries[i].Word < entries[j].Word
	})
	return entries[:min(n, len(entries))]
}

// Analyze counts the words of the texts with the workers and returns the
// Report: Total words, Unique words and the top n. When ctx is already done
// it returns the zero Report and an error that wraps ctx.Err() with the
// context text "analyze: " (so errors.Is(err, context.Canceled) holds).
//
// Exercise 4: combine the pieces (lessons 9 and 12).
func Analyze(ctx context.Context, texts []string, workers, n int) (Report, error) {
	if err := ctx.Err(); err != nil {
		return Report{}, fmt.Errorf("analyze: %w", err)
	}
	counts := CountParallel(texts, workers)
	total := 0
	for _, c := range counts {
		total += c
	}
	return Report{Total: total, Unique: len(counts), Top: TopN(counts, n)}, nil
}
