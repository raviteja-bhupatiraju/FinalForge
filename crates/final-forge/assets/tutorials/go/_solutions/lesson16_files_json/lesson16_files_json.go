// Lesson 16: Files and JSON - os, io, bufio and encoding/json.
//
// Go's I/O is built on two tiny interfaces: io.Reader (Read(p []byte)) and
// io.Writer (Write(p []byte)). Files, network connections, buffers, HTTP
// bodies, compressors and strings.NewReader all implement them, so code that
// takes a Reader works with all of them (and is easy to test with a string).
//
//   - os.ReadFile / os.WriteFile read and write a whole file at once. os.Open,
//     os.Create and os.OpenFile give an *os.File to stream; always defer
//     f.Close(). os.MkdirTemp and t.TempDir make scratch folders; os.ReadDir
//     lists a folder; filepath.Join builds paths for the running OS.
//   - bufio.Scanner reads line by line (or word by word); bufio.NewWriter
//     buffers writes (call Flush).
//   - io.Copy, io.ReadAll, io.TeeReader, io.MultiWriter and io.Pipe combine them.
//   - encoding/json: json.Marshal(v) turns a value into JSON bytes,
//     json.Unmarshal(data, &v) fills a value from JSON. For streams use
//     json.NewEncoder(w).Encode(v) and json.NewDecoder(r).Decode(&v).
//   - Only exported fields take part. Struct tags rename and tune them:
//     `json:"name"`, `json:"port,omitempty"`, `json:"-"` (skip).
//   - Decoding into map[string]any or any gives maps, slices, float64,
//     string, bool and nil - handy for unknown shapes, clumsy otherwise.
//   - Errors are everywhere in I/O: check them (lesson 09).
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
)

// Config is read from JSON.
type Config struct {
	Name  string   `json:"name"`
	Port  int      `json:"port,omitempty"`
	Tags  []string `json:"tags,omitempty"`
	Debug bool     `json:"debug"`
	token string   // private: never in the JSON
}

func main() {
	fmt.Println("== files ==")
	dir, err := os.MkdirTemp("", "gotour")
	if err != nil {
		fmt.Println("cannot make a folder:", err)
		return
	}
	defer os.RemoveAll(dir)
	path := filepath.Join(dir, "notes.txt")
	if err := os.WriteFile(path, []byte("first\nsecond\nthird\n"), 0o644); err != nil {
		fmt.Println(err)
		return
	}
	data, _ := os.ReadFile(path)
	fmt.Printf("%d bytes, %d lines\n", len(data), strings.Count(string(data), "\n"))
	_, err = os.ReadFile(filepath.Join(dir, "missing.txt"))
	fmt.Println("missing file is os.ErrNotExist:", os.IsNotExist(err))

	f, _ := os.Open(path)
	defer f.Close()
	sc := bufio.NewScanner(f)
	for sc.Scan() {
		fmt.Printf("line: %s\n", sc.Text())
	}

	// A Reader can be anything: here a string.
	words := bufio.NewScanner(strings.NewReader("one two  three"))
	words.Split(bufio.ScanWords)
	n := 0
	for words.Scan() {
		n++
	}
	fmt.Println("words:", n)

	fmt.Println("== JSON ==")
	cfg := Config{Name: "demo", Tags: []string{"a", "b"}, token: "secret"}
	out, _ := json.Marshal(cfg)
	fmt.Println(string(out)) // port is omitted (zero), token is private
	pretty, _ := json.MarshalIndent(map[string]any{"ok": true, "n": 3}, "", "  ")
	fmt.Println(string(pretty))

	var back Config
	err = json.Unmarshal([]byte(`{"name":"x","port":9000,"unknown":1}`), &back)
	fmt.Printf("%+v %v\n", back, err)
	var anyValue map[string]any
	_ = json.Unmarshal([]byte(`{"list":[1,2,"x"],"nested":{"k":null}}`), &anyValue)
	fmt.Println(anyValue)
	err = json.Unmarshal([]byte(`{"name": 5}`), &back)
	fmt.Println("wrong type:", err)
	err = json.NewDecoder(strings.NewReader(`{"name": "a"} {"name": "b"}`)).Decode(&back)
	fmt.Println("decoder:", back.Name, err)

	fmt.Println("== exercises ==")
	c, err := LoadConfig(strings.NewReader(`{"name":"srv","tags":["x"]}`))
	fmt.Printf("LoadConfig: %+v %v\n", c, err)
	_, err = LoadConfig(strings.NewReader(`{"port":1}`))
	fmt.Println("LoadConfig without a name:", err)
	_, err = LoadConfig(strings.NewReader(`not json`))
	fmt.Println("LoadConfig with bad JSON fails:", err != nil)
	lines, err := CountLines(path)
	fmt.Println("CountLines:", lines, err)
	saved := filepath.Join(dir, "out.json")
	fmt.Println("SaveJSON:", SaveJSON(saved, map[string]int{"a": 1}))
	text, _ := os.ReadFile(saved)
	fmt.Printf("%q\n", text)
	_ = io.Discard
}

// ---- Exercises -----------------------------------------------------------------

// LoadConfig decodes a Config from JSON read from r. When no port is given
// it uses 8080; a config without a name is an error ("config: name is
// required"); malformed JSON returns the decoder's error.
//
// Exercise 1: json.NewDecoder(r).Decode(&cfg).
func LoadConfig(r io.Reader) (Config, error) {
	var cfg Config
	if err := json.NewDecoder(r).Decode(&cfg); err != nil {
		return Config{}, err
	}
	if cfg.Name == "" {
		return Config{}, fmt.Errorf("config: name is required")
	}
	if cfg.Port == 0 {
		cfg.Port = 8080
	}
	return cfg, nil
}

// CountLines returns the number of lines of the file at path.
//
// Exercise 2: os.Open, defer Close, bufio.Scanner.
func CountLines(path string) (int, error) {
	f, err := os.Open(path)
	if err != nil {
		return 0, err
	}
	defer f.Close()
	n := 0
	sc := bufio.NewScanner(f)
	for sc.Scan() {
		n++
	}
	return n, sc.Err()
}

// SaveJSON writes v to the file at path as JSON indented with two spaces and
// a newline at the end.
//
// Exercise 3: json.MarshalIndent and os.WriteFile.
func SaveJSON(path string, v any) error {
	data, err := json.MarshalIndent(v, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(path, append(data, '\n'), 0o644)
}
