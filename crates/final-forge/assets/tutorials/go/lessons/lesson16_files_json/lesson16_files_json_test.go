package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"gotour/internal/tour"
)

func TestConfigJSONTags(t *testing.T) {
	data, _ := json.Marshal(Config{Name: "n", token: "t"})
	if string(data) != `{"name":"n","debug":false}` {
		t.Errorf("Marshal = %s", data)
	}
}

func TestLoadConfig(t *testing.T) {
	tour.Exercise(t)
	c, err := LoadConfig(strings.NewReader(`{"name":"srv","port":9,"debug":true}`))
	if err != nil || c.Name != "srv" || c.Port != 9 || !c.Debug {
		t.Errorf("LoadConfig = %+v, %v", c, err)
	}
	c, err = LoadConfig(strings.NewReader(`{"name":"srv"}`))
	if err != nil || c.Port != 8080 {
		t.Errorf("default port: %+v, %v", c, err)
	}
	if _, err = LoadConfig(strings.NewReader(`{"port":1}`)); err == nil || !strings.Contains(err.Error(), "name is required") {
		t.Errorf("missing name: %v", err)
	}
	if _, err = LoadConfig(strings.NewReader(`{oops`)); err == nil {
		t.Error("bad JSON must be an error")
	}
}

func TestCountLines(t *testing.T) {
	tour.Exercise(t)
	path := filepath.Join(t.TempDir(), "f.txt") // removed automatically after the test
	if err := os.WriteFile(path, []byte("a\nb\nc"), 0o644); err != nil {
		t.Fatal(err)
	}
	if n, err := CountLines(path); n != 3 || err != nil {
		t.Errorf("CountLines = %d, %v", n, err)
	}
	if _, err := CountLines(filepath.Join(t.TempDir(), "missing")); err == nil {
		t.Error("a missing file must be an error")
	}
}

func TestSaveJSON(t *testing.T) {
	tour.Exercise(t)
	path := filepath.Join(t.TempDir(), "out.json")
	if err := SaveJSON(path, map[string]int{"a": 1}); err != nil {
		t.Fatal(err)
	}
	got, _ := os.ReadFile(path)
	if string(got) != "{\n  \"a\": 1\n}\n" {
		t.Errorf("file = %q", got)
	}
}
