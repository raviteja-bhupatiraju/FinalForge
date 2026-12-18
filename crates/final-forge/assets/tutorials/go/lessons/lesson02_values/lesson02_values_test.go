package main

import (
	"testing"

	"gotour/internal/tour"
)

func TestWeekdayNamesAndSizes(t *testing.T) {
	if Wednesday.String() != "Wed" || Weekday(6).String() != "Sat" {
		t.Errorf("weekday names: %v %v", Wednesday, Weekday(6))
	}
	if KB != 1024 || MB != 1024*1024 || GB != 1<<30 {
		t.Errorf("sizes: %d %d %d", KB, MB, GB)
	}
}

func TestFahrenheit(t *testing.T) {
	tour.Exercise(t)
	for c, want := range map[float64]float64{0: 32, 100: 212, -40: -40, 37: 98.6} {
		if got := Fahrenheit(c); got < want-0.01 || got > want+0.01 {
			t.Errorf("Fahrenheit(%v) = %v, want %v", c, got, want)
		}
	}
}

func TestIsWeekend(t *testing.T) {
	tour.Exercise(t)
	want := map[Weekday]bool{Sunday: true, Monday: false, Wednesday: false, Friday: false, Saturday: true}
	for d, w := range want {
		if got := IsWeekend(d); got != w {
			t.Errorf("IsWeekend(%v) = %v, want %v", d, got, w)
		}
	}
}

func TestHumanSize(t *testing.T) {
	tour.Exercise(t)
	cases := map[int]string{0: "0 B", 512: "512 B", 1023: "1023 B", 2048: "2 KB", 3 * MB: "3 MB", 5*GB + 7: "5 GB", MB - 1: "1023 KB"}
	for n, want := range cases {
		if got := HumanSize(n); got != want {
			t.Errorf("HumanSize(%d) = %q, want %q", n, got, want)
		}
	}
}
