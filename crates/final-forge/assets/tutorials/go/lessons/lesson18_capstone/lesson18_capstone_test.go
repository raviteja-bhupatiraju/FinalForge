package main

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"reflect"
	"testing"

	"gotour/internal/tour"
)

func TestTokenize(t *testing.T) {
	got := Tokenize("The dog's DAY, and... go!")
	if want := []string{"the", "dog's", "day", "and", "go"}; !reflect.DeepEqual(got, want) {
		t.Errorf("Tokenize = %q", got)
	}
}

func TestChunk(t *testing.T) {
	tour.Exercise(t)
	if got := Chunk([]int{1, 2, 3, 4, 5}, 2); !reflect.DeepEqual(got, [][]int{{1, 2}, {3, 4}, {5}}) {
		t.Errorf("Chunk = %v", got)
	}
	if got := Chunk([]string{"a", "b"}, 5); !reflect.DeepEqual(got, [][]string{{"a", "b"}}) {
		t.Errorf("Chunk bigger than the slice = %v", got)
	}
	if got := Chunk([]int{1, 2, 3}, 0); len(got) != 3 {
		t.Errorf("size 0 counts as 1: %v", got)
	}
	if got := Chunk([]int(nil), 3); len(got) != 0 {
		t.Errorf("Chunk(nil) = %v", got)
	}
}

func TestCountParallelAgreesWithOneWorker(t *testing.T) {
	tour.Exercise(t)
	want := map[string]int{}
	for _, text := range sampleTexts {
		for w, n := range countOne(text) {
			want[w] += n
		}
	}
	for _, workers := range []int{1, 2, 8} {
		if got := CountParallel(sampleTexts, workers); !reflect.DeepEqual(got, want) {
			t.Errorf("workers=%d: got %d words, want %d", workers, len(got), len(want))
		}
	}
	if got := CountParallel(nil, 3); len(got) != 0 {
		t.Errorf("no texts: %v", got)
	}
}

func TestTopN(t *testing.T) {
	tour.Exercise(t)
	counts := map[string]int{"b": 2, "a": 2, "c": 5, "d": 1}
	want := []Entry{{"c", 5}, {"a", 2}, {"b", 2}}
	if got := TopN(counts, 3); !reflect.DeepEqual(got, want) {
		t.Errorf("TopN = %v, want %v", got, want)
	}
	if got := TopN(counts, 10); len(got) != 4 {
		t.Errorf("TopN with a large n = %v", got)
	}
}

func TestAnalyze(t *testing.T) {
	tour.Exercise(t)
	rep, err := Analyze(context.Background(), []string{"a b a", "a c"}, 2, 2)
	want := Report{Total: 5, Unique: 3, Top: []Entry{{"a", 3}, {"b", 1}}}
	if err != nil || !reflect.DeepEqual(rep, want) {
		t.Errorf("Analyze = %+v, %v; want %+v", rep, err, want)
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := Analyze(ctx, sampleTexts, 2, 2); !errors.Is(err, context.Canceled) {
		t.Errorf("canceled Analyze = %v", err)
	}
}

func TestHandler(t *testing.T) {
	tour.Exercise(t)
	rec := httptest.NewRecorder()
	Handler([]string{"x y x"}).ServeHTTP(rec, httptest.NewRequest("GET", "/report", nil))
	var rep Report
	if rec.Code != http.StatusOK || json.Unmarshal(rec.Body.Bytes(), &rep) != nil || rep.Total != 3 || rep.Top[0].Word != "x" {
		t.Errorf("%d %s", rec.Code, rec.Body)
	}
}
