// Lesson 17: An HTTP mini-server with net/http and httptest.
//
// The standard library is a complete HTTP client and server.
//
//   - A handler is anything with ServeHTTP(w http.ResponseWriter, r *http.Request);
//     http.HandlerFunc turns a plain function of that shape into one. The
//     ResponseWriter is the response: set headers first (w.Header().Set), then
//     w.WriteHeader(status) (optional, 200 by default), then write the body.
//     The Request holds the method, URL, headers, body and (Go 1.22) path values.
//   - http.ServeMux routes by pattern: "GET /items/{id}" matches that method and
//     path, r.PathValue("id") reads the wildcard; r.URL.Query().Get("name") reads
//     ?name=...; http.Error(w, text, code) answers with an error.
//   - A middleware is a function that takes a handler and returns a handler,
//     wrapping it (logging, authentication, headers).
//   - http.ListenAndServe(":8080", mux) starts a real server. In tests (and in
//     this lesson) net/http/httptest avoids the network: httptest.NewRecorder
//     is a ResponseWriter you can inspect, httptest.NewRequest builds a
//     request, and httptest.NewServer starts a real server on a loopback port
//     for the duration of a test, so http.Get can talk to it.
//   - Always close a response body: defer resp.Body.Close(). An http.Client
//     should have a timeout; the zero http.Client has none.
//   - Handlers run in their own goroutines: protect shared data (lesson 12).
package main

import (
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"strconv"
)

// itemHandler shows a path wildcard: GET /items/42.
func itemHandler(w http.ResponseWriter, r *http.Request) {
	id, err := strconv.Atoi(r.PathValue("id"))
	if err != nil {
		http.Error(w, "id must be a number", http.StatusBadRequest)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	json.NewEncoder(w).Encode(map[string]any{"id": id, "name": fmt.Sprintf("item %d", id)})
}

// NewMux wires the routes of the server.
func NewMux() *http.ServeMux {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /hello", HelloHandler)
	mux.HandleFunc("GET /sum", SumHandler)
	mux.HandleFunc("GET /items/{id}", itemHandler)
	return mux
}

func get(url string) {
	resp, err := http.Get(url)
	if err != nil {
		fmt.Println("error:", err)
		return
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	fmt.Printf("%d %s %q\n", resp.StatusCode, resp.Header.Get("Content-Type"), string(body))
}

func main() {
	fmt.Println("== a handler and a recorder (no network) ==")
	rec := httptest.NewRecorder()
	req := httptest.NewRequest("GET", "/items/7", nil)
	req.SetPathValue("id", "7")
	itemHandler(rec, req)
	fmt.Println(rec.Code, rec.Header().Get("Content-Type"), rec.Body.String())

	fmt.Println("== a real server on a loopback port ==")
	srv := httptest.NewServer(WithHeader(NewMux(), "X-Tour", "go"))
	defer srv.Close()
	get(srv.URL + "/items/42")
	get(srv.URL + "/items/x")
	get(srv.URL + "/nothing")

	fmt.Println("== exercises ==")
	get(srv.URL + "/hello?name=Gopher")
	get(srv.URL + "/hello")
	get(srv.URL + "/sum?a=2&b=40")
	get(srv.URL + "/sum?a=2")
	resp, err := http.Get(srv.URL + "/hello")
	if err == nil {
		resp.Body.Close()
		fmt.Println("X-Tour header:", resp.Header.Get("X-Tour"))
	}
}

// ---- Exercises -----------------------------------------------------------------

// HelloHandler answers "Hello, NAME!" where NAME is the query parameter name,
// or "world" when it is missing. The content type is text/plain.
//
// Exercise 1: r.URL.Query().Get, w.Header().Set, fmt.Fprintf(w, ...).
func HelloHandler(w http.ResponseWriter, r *http.Request) {
	name := r.URL.Query().Get("name")
	if name == "" {
		name = "world"
	}
	w.Header().Set("Content-Type", "text/plain; charset=utf-8")
	fmt.Fprintf(w, "Hello, %s!", name)
}

// SumHandler adds the integer query parameters a and b and answers with the
// JSON object {"sum": N} (content type application/json). When one is missing
// or not a number it answers 400 Bad Request with the text "a and b must be
// integers".
//
// Exercise 2: strconv.Atoi, http.Error, json.NewEncoder(w).Encode.
func SumHandler(w http.ResponseWriter, r *http.Request) {
	q := r.URL.Query()
	a, errA := strconv.Atoi(q.Get("a"))
	b, errB := strconv.Atoi(q.Get("b"))
	if errA != nil || errB != nil {
		http.Error(w, "a and b must be integers", http.StatusBadRequest)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	json.NewEncoder(w).Encode(map[string]int{"sum": a + b})
}

// WithHeader is a middleware: it returns a handler that sets header key to
// value on every response and then calls next.
//
// Exercise 3: return http.HandlerFunc(func(w, r) { ... }).
func WithHeader(next http.Handler, key, value string) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set(key, value)
		next.ServeHTTP(w, r)
	})
}
