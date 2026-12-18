package main

import (
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"gotour/internal/tour"
)

// do sends a request straight to a handler: no network, no port.
func do(h http.Handler, method, target string) *httptest.ResponseRecorder {
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, httptest.NewRequest(method, target, nil))
	return rec
}

func TestItemRoute(t *testing.T) {
	rec := do(NewMux(), "GET", "/items/5")
	if rec.Code != 200 || !strings.Contains(rec.Body.String(), `"id":5`) {
		t.Errorf("%d %s", rec.Code, rec.Body)
	}
	if rec := do(NewMux(), "GET", "/items/x"); rec.Code != http.StatusBadRequest {
		t.Errorf("bad id: %d", rec.Code)
	}
	if rec := do(NewMux(), "POST", "/items/5"); rec.Code != http.StatusMethodNotAllowed {
		t.Errorf("POST: %d", rec.Code)
	}
}

func TestHello(t *testing.T) {
	tour.Exercise(t)
	rec := do(NewMux(), "GET", "/hello?name=Ann")
	if rec.Code != 200 || rec.Body.String() != "Hello, Ann!" {
		t.Errorf("%d %q", rec.Code, rec.Body)
	}
	if got := do(NewMux(), "GET", "/hello").Body.String(); got != "Hello, world!" {
		t.Errorf("default name: %q", got)
	}
	if ct := rec.Header().Get("Content-Type"); !strings.HasPrefix(ct, "text/plain") {
		t.Errorf("Content-Type = %q", ct)
	}
}

func TestSum(t *testing.T) {
	tour.Exercise(t)
	rec := do(NewMux(), "GET", "/sum?a=2&b=40")
	if rec.Code != 200 || strings.TrimSpace(rec.Body.String()) != `{"sum":42}` {
		t.Errorf("%d %q", rec.Code, rec.Body)
	}
	if ct := rec.Header().Get("Content-Type"); ct != "application/json" {
		t.Errorf("Content-Type = %q", ct)
	}
	bad := do(NewMux(), "GET", "/sum?a=2")
	if bad.Code != http.StatusBadRequest || !strings.Contains(bad.Body.String(), "a and b must be integers") {
		t.Errorf("bad input: %d %q", bad.Code, bad.Body)
	}
}

func TestWithHeaderOverARealServer(t *testing.T) {
	tour.Exercise(t)
	srv := httptest.NewServer(WithHeader(NewMux(), "X-Tour", "go"))
	defer srv.Close()
	resp, err := http.Get(srv.URL + "/hello?name=net")
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	if resp.Header.Get("X-Tour") != "go" || string(body) != "Hello, net!" {
		t.Errorf("header %q, body %q", resp.Header.Get("X-Tour"), body)
	}
}
